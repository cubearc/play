//! Native transport for Core-owned data execution and explicit host availability.
mod parallel;

use crate::{
    Result,
    protocol::{self, Invocation},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use cube_core::operations::contracts::canonical_value;
use cube_core::operations::execution::{self as core, Budget, Effects, Representation};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufReader, Read};

fn budget() -> Budget {
    Budget {
        input_bytes: protocol::contract().input_bytes,
        output_bytes: protocol::contract().output_bytes,
        ..Budget::default()
    }
}
const CIPHERTEXT_BYTES: usize = cube_core::asymmetric::homomorphic::Profile::Ckks.bytes();
const CIPHERTEXT_PAIR_BYTES: usize = 2 * CIPHERTEXT_BYTES;

// Apply the extra budget only to fixed-width profiles that need it. Core
// validates each port and the caller's explicit profile independently.
fn large_ciphertext_output(operation: &str) -> bool {
    use cube_core::asymmetric::homomorphic::{BFV_ADD, BGV_ADD, CKKS_ADD};
    matches!(operation, BFV_ADD | BGV_ADD | CKKS_ADD)
}

fn large_binary_input(operation: &str) -> bool {
    use cube_core::asymmetric::alternate_kem::{FRODO, MCELIECE};
    large_ciphertext_output(operation) || matches!(operation, FRODO | MCELIECE)
}

fn legacy_file_input(operation: &str) -> bool {
    cube_core::legacy::profiles::OPERATIONS
        .iter()
        .any(|profile| profile.id == operation)
}

fn graph_node_budget(operation: &str) -> Budget {
    let mut limits = budget();
    if large_binary_input(operation) {
        limits.input_bytes =
            CIPHERTEXT_PAIR_BYTES + cube_core::asymmetric::homomorphic::MAX_PARAMETERS;
    } else if legacy_file_input(operation) {
        let contract = protocol::contract();
        limits.input_bytes = contract.file_bytes + contract.pipeline_parameter_bytes;
    }
    if large_ciphertext_output(operation) {
        limits.output_bytes = CIPHERTEXT_BYTES;
    }
    limits
}

pub(crate) fn graph_output_limit(graph: &crate::graph::Definition) -> usize {
    let ordinary = protocol::contract().output_bytes;
    if graph
        .nodes
        .iter()
        .any(|node| large_ciphertext_output(&node.operation))
    {
        ordinary + CIPHERTEXT_BYTES
    } else {
        ordinary
    }
}

fn slot_consumers<'a>(
    graph: &'a crate::graph::Definition,
    name: &'a str,
) -> impl Iterator<Item = &'a str> {
    graph.nodes.iter().filter_map(move |node| {
        node.inputs.values().any(
            |source| matches!(source, crate::graph::Source::Input { name: input } if input == name),
        ).then_some(node.operation.as_str())
    })
}

#[derive(Default)]
struct GraphOutputBytes {
    ordinary: usize,
    ciphertext: usize,
}

impl GraphOutputBytes {
    fn reserve(&mut self, operation: &str, bytes: usize) -> Result<()> {
        let limit = graph_node_budget(operation).output_bytes;
        let total = if large_ciphertext_output(operation) {
            &mut self.ciphertext
        } else {
            &mut self.ordinary
        };
        let size = total.checked_add(bytes).ok_or("output_limit")?;
        if size > limit {
            return Err("output_limit");
        }
        *total = size;
        Ok(())
    }
}

fn failure(error: core::Failure) -> &'static str {
    error.0
}
fn availability(e: &core::Executable, retain_private: bool) -> Result<()> {
    match e.effects {
        Effects::Pure | Effects::MonotonicClock => (),
    }
    if requires_private_retention(&e.contract) && !retain_private {
        return Err("retention_policy_unavailable");
    }
    Ok(())
}
fn executable(operation: &str) -> Result<core::Executable> {
    let e = core::describe(operation, budget()).map_err(failure)?;
    availability(&e, false)?;
    Ok(e)
}
pub(crate) fn requires_private_retention(
    contract: &cube_core::operations::contracts::Contract,
) -> bool {
    contract.policy.private_input
        || contract.policy.private_output
        || !contract.policy.sensitive_parameters.is_empty()
}
fn supported(operation: &str) -> Result<core::Executable> {
    let e = core::describe(operation, budget()).map_err(failure)?;
    availability(&e, true)?;
    Ok(e)
}
pub fn validate_configuration(operation: &str, version: u32, parameters: &Value) -> Result<()> {
    validate_configuration_with_retention(operation, version, parameters, false)
}
pub(crate) fn validate_configuration_with_retention(
    operation: &str,
    version: u32,
    parameters: &Value,
    retain_private: bool,
) -> Result<()> {
    let e = core::describe(operation, budget()).map_err(failure)?;
    availability(&e, retain_private)?;
    core::validate_parameters(
        operation,
        version,
        &canonical_value(parameters.clone()),
        budget(),
    )
    .map_err(failure)
}
pub fn parameters(operation: &str) -> Result<Value> {
    Ok(executable(operation)?.parameters)
}
fn image(input: &str) -> Result<cube_core::image::Image> {
    let data = STANDARD.decode(input).map_err(|_| "invalid_image")?;
    if data.len() > protocol::contract().image_bytes || !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("invalid_image");
    }
    cube_core::image::Image::decode(&data).map_err(|_| "invalid_image")
}
pub fn empty_value(representation: Representation) -> Result<Value> {
    match representation {
        Representation::Text => Ok(json!("")),
        Representation::Bytes => Ok(json!({"base64":""})),
        Representation::ByteArray => Ok(json!([])),
        Representation::Json => Ok(Value::Null),
        Representation::ImageSamples => Err("invalid_binding"),
    }
}
pub fn named_inputs(invocation: &Invocation) -> Result<Value> {
    let e = executable(&invocation.operation)?;
    let primary = e
        .contract
        .inputs
        .iter()
        .find(|p| {
            e.inputs
                .get(&p.name)
                .is_some_and(|r| *r != Representation::Json)
        })
        .ok_or("contract_mismatch")?;
    let mut inputs = serde_json::Map::new();
    for port in &e.contract.inputs {
        let representation = *e.inputs.get(&port.name).ok_or("contract_mismatch")?;
        let value = if port.name == primary.name {
            match representation {
                Representation::Text => json!(invocation.input),
                Representation::Bytes => json!({"base64":invocation.input}),
                Representation::ImageSamples => {
                    json!(cube_core::operations::contracts::values::Image::from(
                        &image(&invocation.input)?
                    ))
                }
                _ => return Err("contract_mismatch"),
            }
        } else if port.required {
            empty_value(representation)?
        } else {
            continue;
        };
        inputs.insert(port.name.clone(), value);
    }
    Ok(Value::Object(inputs))
}
pub fn validate(invocation: &Invocation) -> Result<()> {
    let e = executable(&invocation.operation)?;
    let maximum = if e
        .inputs
        .values()
        .any(|r| matches!(r, Representation::ImageSamples | Representation::Bytes))
    {
        protocol::contract().image_bytes.div_ceil(3) * 4
    } else {
        protocol::contract().input_bytes
    };
    if invocation.input.len() > maximum {
        return Err("input_limit");
    }
    validate_configuration(
        &invocation.operation,
        invocation.operation_version,
        &invocation.parameters,
    )?;
    core::validate(
        &invocation.operation,
        invocation.operation_version,
        &named_inputs(invocation)?,
        &canonical_value(invocation.parameters.clone()),
        budget(),
    )
    .map_err(failure)
}
// Worker transport keeps legacy single values and named maps for multiple
// ports. Large ciphertexts use the named Base64 form to fit the frame parser's
// JSON node budget.
fn raw_outputs(operation: &str, named: &Value) -> Result<Value> {
    let e = supported(operation)?;
    if e.outputs.len() != 1 || large_ciphertext_output(operation) {
        return Ok(json!({"ports":named}));
    }
    let (name, representation) = e.outputs.first_key_value().ok_or("contract_mismatch")?;
    let v = named.get(name).ok_or("invalid_response")?;
    match representation {
        Representation::Text => Ok(json!({"text":v})),
        Representation::Bytes => Ok(
            json!({"bytes":STANDARD.decode(v["base64"].as_str().ok_or("invalid_response")?).map_err(|_|"invalid_response")?}),
        ),
        Representation::ByteArray => Ok(json!({"bytes":v})),
        Representation::Json => Ok(json!({"value":v})),
        Representation::ImageSamples => Ok(json!({"image":v})),
    }
}
pub fn named_outputs(operation: &str, output: &Value) -> Result<Value> {
    let e = supported(operation)?;
    let named = if let Some(ports) = output.get("ports") {
        ports.clone()
    } else {
        if e.outputs.len() != 1 {
            return Err("invalid_response");
        }
        let (name, representation) = e.outputs.first_key_value().ok_or("contract_mismatch")?;
        let value = match representation {
            Representation::Text => output.get("text").cloned().ok_or("invalid_response")?,
            Representation::Json => output.get("value").cloned().ok_or("invalid_response")?,
            Representation::Bytes => {
                let data: Vec<u8> = serde_json::from_value(output["bytes"].clone())
                    .map_err(|_| "invalid_response")?;
                json!(cube_core::operations::contracts::values::Bytes { data })
            }
            Representation::ByteArray => output.get("bytes").cloned().ok_or("invalid_response")?,
            Representation::ImageSamples => {
                output.get("image").cloned().ok_or("invalid_response")?
            }
        };
        json!({name.clone():value})
    };
    e.contract
        .validate_outputs(&named)
        .map_err(|_| "invalid_response")?;
    if core::output_size(operation, &named).map_err(failure)?
        > graph_node_budget(operation).output_bytes
    {
        return Err("output_limit");
    }
    Ok(named)
}
fn installed_executors() -> Result<&'static Vec<core::Executable>> {
    static EXECUTORS: std::sync::OnceLock<Result<Vec<core::Executable>>> =
        std::sync::OnceLock::new();
    EXECUTORS
        .get_or_init(|| core::catalog(budget()).map_err(failure))
        .as_ref()
        .map_err(|code| *code)
}
/// Resolve a semantic input's physical representation from installed Core contracts.
/// Ambiguous types cannot acquire Asset authority through a label.
pub fn asset_representation(semantic: &str) -> Result<Representation> {
    let mut selected = None;
    for executable in installed_executors()? {
        for port in executable
            .contract
            .inputs
            .iter()
            .filter(|p| p.semantic_type == semantic)
        {
            let representation = *executable
                .inputs
                .get(&port.name)
                .ok_or("contract_mismatch")?;
            if selected.is_some_and(|old| old != representation) {
                return Err("unsupported_asset_type");
            }
            selected = Some(representation);
        }
    }
    selected.ok_or("unsupported_asset_type")
}
fn installed_catalog() -> Result<&'static Vec<Value>> {
    static CATALOG: std::sync::OnceLock<Result<Vec<Value>>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        installed_executors()?.iter().map(|e| {
            let d = cube_core::operations::require(e.operation).map_err(|_| "contract_mismatch")?;
            // Capability discovery exposes the consent requirement; node validation
            // still refuses private retention unless its saved flag is explicit.
            let availability = match availability(e, true) {
                Ok(()) => json!({"state":"available"}),
                Err(reason) => json!({"state":"unavailable","reason":reason}),
            };
            let mut entry = json!({"operation":e.operation,"operation_version":e.contract.operation_version,
                "name":d.metadata().map_or(d.command,|m|m.canonical_name),"description":d.description,
                "input_type":e.contract.inputs.first().map_or("none",|p|p.semantic_type.as_str()),
                "parameters":e.parameters,"availability":availability,
                "execution":{"effects":e.effects,"inputs":e.inputs,"outputs":e.outputs},"contract":e.contract});
            if requires_private_retention(&e.contract) { entry["requires_private_retention"] = json!(true); }
            Ok(entry)
        }).collect()
    }).as_ref().map_err(|code| *code)
}
pub fn catalog() -> Result<Value> {
    Ok(json!(installed_catalog()?))
}
/// Page immutable installed metadata without increasing the private frame ceiling.
pub fn catalog_page(offset: usize) -> Result<Value> {
    let catalog = installed_catalog()?;
    if offset >= catalog.len() && !(offset == 0 && catalog.is_empty()) {
        return Err("invalid_catalog_offset");
    }
    let mut entries = Vec::new();
    // Reserve the envelope including the largest request ID and continuation fields.
    let maximum = protocol::contract().frame_bytes.saturating_sub(256);
    let mut bytes = 0usize;
    for entry in catalog.iter().skip(offset).take(8) {
        let size = serde_json::to_vec(entry)
            .map_err(|_| "contract_mismatch")?
            .len()
            + 1;
        if bytes + size > maximum {
            if entries.is_empty() {
                return Err("catalog_entry_limit");
            }
            break;
        }
        bytes += size;
        entries.push(entry);
    }
    let next = offset + entries.len();
    Ok(
        json!({"offset":offset,"total":catalog.len(),"nextOffset":(next < catalog.len()).then_some(next),"operations":entries}),
    )
}
fn execute(invocation: Invocation) -> Result<Value> {
    validate(&invocation)?;
    let named = core::execute(
        &invocation.operation,
        invocation.operation_version,
        &named_inputs(&invocation)?,
        &canonical_value(invocation.parameters.clone()),
        budget(),
    )
    .map_err(failure)?;
    raw_outputs(&invocation.operation, &named)
}

/// Receive one bounded task and keep watching the private owner pipe. EOF,
/// another byte or a read failure terminates the process, even during Core work.
/// Call after applying the native policy; a failed watcher prevents execution.
pub fn receive_task() -> Result<Task> {
    let mut input = BufReader::new(io::stdin());
    let bytes = protocol::read_frame(&mut input)?.ok_or("invalid_frame")?;
    if !input.buffer().is_empty() {
        return Err("invalid_frame");
    }
    let value =
        cube_core::pipeline::json::parse(std::str::from_utf8(&bytes).map_err(|_| "invalid_frame")?)
            .map_err(|_| "invalid_frame")?;
    let task: Task = serde_json::from_value(value).map_err(|_| "invalid_command")?;
    std::thread::Builder::new()
        .name("worker-owner".into())
        .spawn(move || {
            let _ = input.read(&mut [0]);
            // No destructors or stdout locks: the main thread may be inside an
            // operation. There are no child processes under the native policy.
            std::process::exit(1);
        })
        .map_err(|_| "owner_watch_unavailable")?;
    Ok(task)
}

pub fn run() -> Result<()> {
    crate::native::restrict()?;
    let task = receive_task()?;
    let mut stdout = io::stdout().lock();
    let outcome = match task {
        Task::Probe { invocation } => {
            crate::native::seal_threads().and_then(|()| execute(invocation))
        }
        Task::Pipeline { invocation } => {
            execute_pipeline_in_worker(invocation, |v| protocol::write_frame(&mut stdout, &v))
        }
    };
    let result = match outcome {
        Ok(output) => json!({"status":"completed", "output":output}),
        Err(code) => json!({"status":"failed", "code":code}),
    };
    protocol::write_frame(&mut stdout, &result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invokes_real_core_and_preserves_unicode() {
        let invocation = Invocation {
            operation: "cipher.rot13".into(),
            parameters: parameters("cipher.rot13").unwrap(),
            operation_version: 1,
            input: "Hello, ação!".into(),
        };
        assert_eq!(execute(invocation).unwrap(), json!({"text":"Uryyb, nçãb!"}));
        let invocation = Invocation {
            operation: "esolang.brainfuck.execute".into(),
            parameters: parameters("esolang.brainfuck.execute").unwrap(),
            operation_version: 2,
            input: "++++++++[>++++++++<-]>+.".into(),
        };
        assert_eq!(execute(invocation).unwrap(), json!({"bytes":[65]}));
    }

    #[test]
    fn pixel_adapter_uses_real_core_samples_and_catalog_filters_match_contracts() {
        let input = STANDARD.encode(include_bytes!("../../../tests/fixtures/sample.png"));
        let invocation = Invocation {
            operation: "image.pixels.read".into(),
            parameters: parameters("image.pixels.read").unwrap(),
            operation_version: 1,
            input,
        };
        assert_eq!(
            execute(invocation.clone()).unwrap(),
            json!({"bytes":[20,80,50]})
        );
        let inputs = named_inputs(&invocation).unwrap();
        let contract = cube_core::operations::require("image.pixels.read")
            .unwrap()
            .contract()
            .unwrap();
        contract.validate_inputs(&inputs).unwrap();
        contract
            .validate_parameters(&parameters("image.pixels.read").unwrap())
            .unwrap();
        contract
            .validate_outputs(
                &named_outputs("image.pixels.read", &json!({"bytes":[20,80,50]})).unwrap(),
            )
            .unwrap();
        let entries = catalog().unwrap();
        for (operation, kind) in [
            ("cipher.rot13", "text"),
            ("esolang.brainfuck.execute", "text"),
            ("image.pixels.read", "image.samples"),
        ] {
            assert_eq!(
                entries
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|e| e["operation"] == operation)
                    .unwrap()["input_type"],
                kind
            );
        }
        let mut bad = invocation;
        bad.input = "invalid".into();
        assert_eq!(execute(bad), Err("invalid_image"));
    }

    #[test]
    fn rejects_uninstalled_versions_and_unbounded_inputs() {
        let mut invocation = Invocation {
            operation: "cipher.rot13".into(),
            parameters: parameters("cipher.rot13").unwrap(),
            operation_version: 2,
            input: "hello".into(),
        };
        assert_eq!(validate(&invocation), Err("contract_mismatch"));
        invocation.operation_version = 1;
        invocation.input = "x".repeat(protocol::contract().input_bytes + 1);
        assert_eq!(validate(&invocation), Err("input_limit"));
        invocation.input.clear();
        invocation.operation = "shell".into();
        assert_eq!(validate(&invocation), Err("unsupported_operation"));
    }
}

#[cfg(test)]
mod configuration_tests {
    use super::*;
    #[test]
    fn saved_coordinates_are_executed_by_core_and_invalid_coordinates_are_rejected_before_admission()
     {
        let data = include_bytes!("../../../tests/fixtures/sample.png");
        let mut invocation = Invocation {
            operation: "image.pixels.read".into(),
            operation_version: 1,
            input: STANDARD.encode(data),
            parameters: json!({"x":1,"y":0,"expand_palette":false}),
        };
        let expected = cube_core::image::Image::decode(data)
            .unwrap()
            .pixel(1, 0)
            .unwrap();
        assert_ne!(
            expected,
            cube_core::image::Image::decode(data)
                .unwrap()
                .pixel(0, 0)
                .unwrap()
        );
        assert_eq!(
            execute(invocation.clone()).unwrap(),
            json!({"bytes":expected})
        );
        invocation.parameters["x"] = json!(u32::MAX);
        assert_eq!(validate(&invocation), Err("invalid_parameters"));
    }
    #[test]
    fn saved_brainfuck_limits_are_effective_and_cannot_raise_native_caps() {
        let mut invocation = Invocation {
            operation: "esolang.brainfuck.execute".into(),
            operation_version: 2,
            input: "++.".into(),
            parameters: parameters("esolang.brainfuck.execute").unwrap(),
        };
        invocation.parameters["max_instructions"] = json!(1);
        assert_eq!(execute(invocation.clone()), Err("operation_failed"));
        invocation.parameters["max_instructions"] = json!(1000000);
        invocation.parameters["max_output_bytes"] = json!(16385);
        assert_eq!(validate(&invocation), Err("input_limit"));
    }
}

#[derive(Clone, Debug, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineInvocation {
    pub definition: crate::graph::Definition,
    pub inputs: std::collections::BTreeMap<String, InputValue>,
}
#[derive(serde::Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    Probe { invocation: Invocation },
    Pipeline { invocation: PipelineInvocation },
}

#[derive(Clone, Debug, serde::Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InputValue {
    Text { text: String },
    Image { png: String },
    Bytes { base64: String },
    Structured { value: Value },
}
impl InputValue {
    fn canonical(&self, representation: Representation) -> Result<Value> {
        match self {
            Self::Text { text } => Ok(json!(text)),
            Self::Structured { value } => Ok(canonical_value(value.clone())),
            Self::Bytes { base64 } => {
                if representation == Representation::ByteArray {
                    Ok(json!(
                        STANDARD.decode(base64).map_err(|_| "invalid_binding")?
                    ))
                } else {
                    Ok(json!({"base64":base64}))
                }
            }
            Self::Image { png } => Ok(json!(
                cube_core::operations::contracts::values::Image::from(&image(png)?)
            )),
        }
    }
}
pub fn validate_pipeline(invocation: &PipelineInvocation) -> Result<()> {
    invocation.definition.validate_execution()?;
    let required = invocation.definition.required_inputs();
    if invocation
        .inputs
        .keys()
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>()
        != required
    {
        return Err("invalid_binding");
    }
    let mut input_bytes = 0usize;
    let mut profile_bytes = 0usize;
    let mut legacy_bytes = 0usize;
    let limits = protocol::contract();
    let mut image_bytes = 0usize;
    for (name, value) in &invocation.inputs {
        let representation = invocation.definition.input_representation(name)?;
        match value {
            InputValue::Text { text } if representation == Representation::Text => {
                input_bytes = input_bytes.checked_add(text.len()).ok_or("input_limit")?;
            }
            InputValue::Bytes { base64 }
                if matches!(
                    representation,
                    Representation::Bytes | Representation::ByteArray
                ) =>
            {
                // Shared sources keep the stricter bound when a consumer uses it.
                let consumers = || slot_consumers(&invocation.definition, name);
                let (total, limit) = if consumers().all(large_binary_input) {
                    (&mut profile_bytes, CIPHERTEXT_PAIR_BYTES)
                } else if consumers().all(legacy_file_input) {
                    (&mut legacy_bytes, limits.file_bytes)
                } else {
                    (&mut input_bytes, limits.input_bytes)
                };
                if base64.len() > limit.div_ceil(3) * 4 {
                    return Err("input_limit");
                }
                let bytes = STANDARD.decode(base64).map_err(|_| "invalid_binding")?;
                if STANDARD.encode(&bytes) != *base64 {
                    return Err("invalid_binding");
                }
                *total = total.checked_add(bytes.len()).ok_or("input_limit")?;
                if *total > limit {
                    return Err("input_limit");
                }
            }
            InputValue::Structured { value } if representation == Representation::Json => {
                input_bytes = input_bytes
                    .checked_add(
                        serde_json::to_vec(value)
                            .map_err(|_| "invalid_binding")?
                            .len(),
                    )
                    .ok_or("input_limit")?;
            }
            InputValue::Image { png } if representation == Representation::ImageSamples => {
                if png.len() > protocol::contract().image_bytes.div_ceil(3) * 4 {
                    return Err("input_limit");
                }
                let data = STANDARD.decode(png).map_err(|_| "invalid_image")?;
                image_bytes = image_bytes.checked_add(data.len()).ok_or("input_limit")?;
                image(png)?;
            }
            _ => return Err("contract_mismatch"),
        }
    }
    if input_bytes > protocol::contract().input_bytes
        || image_bytes > protocol::contract().image_bytes
    {
        return Err("input_limit");
    }
    for node in &invocation.definition.nodes {
        // Preflight materialized inputs before admission. Dependencies are
        // checked at their execution boundary once their outputs exist.
        let mut values = serde_json::Map::new();
        for (port, source) in &node.inputs {
            let value = match source {
                crate::graph::Source::Input { name } => invocation
                    .inputs
                    .get(name)
                    .ok_or("invalid_binding")?
                    .canonical(invocation.definition.input_representation(name)?)?,
                crate::graph::Source::Literal { value } => canonical_value(value.clone()),
                crate::graph::Source::Output { .. } => continue,
            };
            values.insert(port.clone(), value);
        }
        if values.len() == node.inputs.len() {
            core::validate(
                &node.operation,
                node.operation_version,
                &Value::Object(values),
                &canonical_value(node.parameters.clone()),
                graph_node_budget(&node.operation),
            )
            .map_err(failure)?;
        }
    }
    Ok(())
}
pub fn execute_pipeline(
    invocation: PipelineInvocation,
    emit: impl FnMut(Value) -> Result<()>,
) -> Result<Value> {
    execute_pipeline_with_policy(invocation, emit, || Ok(()))
}
/// Continue a received task after the fresh worker's base policy has been applied.
/// Production and supervisor probes share the final native thread seal.
pub fn execute_pipeline_in_worker(
    invocation: PipelineInvocation,
    emit: impl FnMut(Value) -> Result<()>,
) -> Result<Value> {
    execute_pipeline_with_policy(invocation, emit, crate::native::seal_threads)
}

fn execute_pipeline_with_policy(
    invocation: PipelineInvocation,
    mut emit: impl FnMut(Value) -> Result<()>,
    policy: impl FnOnce() -> Result<()>,
) -> Result<Value> {
    parallel::with_pool(execute_node, policy, |pool| {
        execute_graph(&invocation, &mut emit, pool)
    })
}
fn execute_node((node, values): (crate::graph::Node, Value)) -> Result<Value> {
    core::execute(
        &node.operation,
        node.operation_version,
        &values,
        &canonical_value(node.parameters.clone()),
        graph_node_budget(&node.operation),
    )
    .map_err(failure)
}
fn execute_graph(
    invocation: &PipelineInvocation,
    emit: &mut impl FnMut(Value) -> Result<()>,
    pool: &mut parallel::Pool<(crate::graph::Node, Value), Value>,
) -> Result<Value> {
    use std::collections::BTreeMap;
    validate_pipeline(invocation)?;
    let mut outputs: BTreeMap<uuid::Uuid, Value> = BTreeMap::new();
    let mut pending = invocation.definition.schedule()?;
    let mut used = GraphOutputBytes::default();
    let mut final_output = Value::Null;
    while !pending.is_empty() {
        let ready = pending
            .iter()
            .copied()
            .filter(|id| {
                invocation
                    .definition
                    .node(*id)
                    .is_ok_and(|n| n.dependencies().all(|id| outputs.contains_key(&id)))
            })
            .take(protocol::contract().parallel_nodes)
            .collect::<Vec<_>>();
        if ready.is_empty() {
            return Err("invalid_connection");
        }
        let tasks = ready
            .iter()
            .map(|id| {
                let node = invocation.definition.node(*id)?;
                let values = pipeline_inputs(invocation, node, &outputs)?;
                core::validate(
                    &node.operation,
                    node.operation_version,
                    &values,
                    &canonical_value(node.parameters.clone()),
                    graph_node_budget(&node.operation),
                )
                .map_err(failure)?;
                Ok((*id, (node.clone(), values)))
            })
            .collect::<Result<Vec<_>>>()?;
        let results = pool.batch(tasks, |id| emit(json!({"type":"node_started","nodeId":id})))?;
        if let Some(output) = finish_wave(
            &invocation.definition,
            ready.iter().copied().zip(results),
            &mut outputs,
            &mut used,
            emit,
        )? {
            final_output = output;
        }
        pending.retain(|id| !ready.contains(id));
    }
    Ok(final_output)
}

fn bounded_output(
    node: &crate::graph::Node,
    named: &Value,
    used: &mut GraphOutputBytes,
) -> Result<Value> {
    used.reserve(
        &node.operation,
        core::output_size(&node.operation, named).map_err(failure)?,
    )?;
    raw_outputs(&node.operation, named)
}

fn finish_wave(
    graph: &crate::graph::Definition,
    results: impl Iterator<Item = (uuid::Uuid, Result<Value>)>,
    outputs: &mut std::collections::BTreeMap<uuid::Uuid, Value>,
    used: &mut GraphOutputBytes,
    emit: &mut impl FnMut(Value) -> Result<()>,
) -> Result<Option<Value>> {
    let mut failed = None;
    let mut final_output = None;
    for (id, result) in results {
        let node = graph.node(id)?;
        match result.and_then(|named| bounded_output(node, &named, used).map(|raw| (raw, named))) {
            Ok((raw, named)) => {
                emit(
                    json!({"type":"node_finished","nodeId":id,"status":"completed","output":raw}),
                )?;
                outputs.insert(id, named);
                if id == graph.output {
                    final_output = Some(raw);
                }
            }
            Err(code) => {
                // Preserve completed siblings; never dispatch another wave after a failure.
                emit(json!({"type":"node_finished","nodeId":id,"status":"failed","code":code}))?;
                failed.get_or_insert(code);
            }
        }
    }
    match failed {
        Some(code) => Err(code),
        None => Ok(final_output),
    }
}

fn pipeline_inputs(
    invocation: &PipelineInvocation,
    node: &crate::graph::Node,
    outputs: &std::collections::BTreeMap<uuid::Uuid, Value>,
) -> Result<Value> {
    use crate::graph::Source;
    let mut values = serde_json::Map::new();
    for (port, binding) in &node.inputs {
        let value = match binding {
            Source::Input { name } => invocation
                .inputs
                .get(name)
                .ok_or("invalid_binding")?
                .canonical(invocation.definition.input_representation(name)?)?,
            Source::Literal { value } => canonical_value(value.clone()),
            Source::Output { node_id, port } => outputs
                .get(node_id)
                .and_then(|v| v.get(port))
                .ok_or("invalid_connection")?
                .clone(),
        };
        values.insert(port.clone(), value);
    }
    Ok(Value::Object(values))
}

#[cfg(test)]
mod registry_tests {
    use super::*;
    #[test]
    fn native_catalog_discovers_core_executors_and_declares_host_availability() {
        let native = catalog().unwrap();
        let installed = cube_core::operations::execution::catalog(Default::default()).unwrap();
        let ids = native
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["operation"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids, installed.iter().map(|e| e.operation).collect());
        assert!(ids.contains("text.reverse"));
        assert!(ids.contains("image.pixels.export"));
        for entry in native.as_array().unwrap() {
            let result = validate_configuration(
                entry["operation"].as_str().unwrap(),
                entry["operation_version"].as_u64().unwrap() as u32,
                &entry["parameters"],
            );
            if entry["availability"]["state"] == "unavailable" {
                assert_eq!(
                    result.unwrap_err(),
                    entry["availability"]["reason"].as_str().unwrap()
                );
            }
        }
    }
    #[test]
    fn discovers_text_reverse_and_preserves_both_spiral_output_ports() {
        let invocation = Invocation {
            operation: "text.reverse".into(),
            operation_version: 1,
            input: "abc".into(),
            parameters: json!({}),
        };
        assert_eq!(execute(invocation).unwrap(), json!({"text":"cba"}));
        let im = cube_core::image::Image::from_bytes(
            3,
            3,
            cube_core::image::ColorModel::Gray,
            b"Gur!! lrx",
            &[],
            &[],
        )
        .unwrap();
        let inputs = json!({"input":cube_core::operations::contracts::values::Image::from(&im)});
        let output = cube_core::operations::execution::execute(
            "image.pixels.export",
            1,
            &inputs,
            &json!({"traversal":"spiral_cw"}),
            Default::default(),
        )
        .unwrap();
        let raw = json!({"ports":output});
        let named = named_outputs("image.pixels.export", &raw).unwrap();
        assert_eq!(named["data"]["base64"], STANDARD.encode(b"Gur xrl!!"));
        assert_eq!(named["output"]["traversal"], "spiral_cw");
    }
}
