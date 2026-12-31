import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { Cli } from "./cli.ts";
import { contract } from "./contract.ts";
import { Engine } from "./engine.ts";
import { nativeFiles } from "./native-files.ts";
import type {
  ExplorationView,
  MutationResult,
  WorkspaceView,
} from "./workspace-contract.ts";

const native = new URL("../desktop-native/", import.meta.url);
const binary = (name: string) => fileURLToPath(new URL(name, native));
test("real Cube CLI scopes reads and shares idempotent Run admission and cancellation", async () => {
  const root = await mkdtemp(join(tmpdir(), "play-cli-"));
  const engine = await Engine.connect(
    binary(nativeFiles().engine),
    process.platform === "darwin"
      ? binary("SupervisionProbe.app/Contents/MacOS/play-engine")
      : binary(
          process.platform === "win32"
            ? "native-supervision-probe.exe"
            : "native-supervision-probe",
        ),
    root,
  );
  const cli = new Cli(binary(nativeFiles().cli), engine);
  try {
    const w = (await engine.workspace({
      kind: "create",
      key: randomUUID(),
      title: "CLI workspace",
    })) as WorkspaceView;
    const e = (await engine.workspace({
      kind: "create_exploration",
      workspace_id: w.id,
      key: randomUUID(),
      title: "Private exploration",
    })) as MutationResult;
    assert.ok(e.explorationId && e.stageId);
    const context = {
      workspace_id: w.id,
      exploration_id: e.explorationId,
      stage_id: e.stageId,
    };
    await engine.workspace({
      kind: "add_text",
      context,
      key: randomUUID(),
      title: "Cipher",
      text: "Uryyb",
    });
    const v = (await engine.workspace({
      kind: "open_exploration",
      workspace_id: w.id,
      exploration_id: e.explorationId,
      stage_id: e.stageId,
    })) as ExplorationView;
    const block = v.stage.blocks.find((b) => b.kind === "asset");
    assert.ok(block && block.kind === "asset");
    const intent = {
      kind: "asset" as const,
      context,
      asset_id: block.asset.id,
      revision: block.asset.revision,
    };
    assert.deepEqual(await cli.execute(intent), block.asset);
    await assert.rejects(
      cli.execute({
        ...intent,
        context: { ...context, stage_id: randomUUID() },
      }),
      /not_found/,
    );
    await assert.rejects(
      cli.execute({
        ...intent,
        context: { ...context, workspace_id: randomUUID() },
      }),
      /workspace_mismatch/,
    );
    assert.deepEqual(await cli.execute(intent), block.asset);
    if (["darwin", "linux", "win32"].includes(process.platform)) {
      const trail = v.trails.find((t) => t.source.id === block.asset.id);
      assert.ok(trail?.pipeline);
      const request = {
        context,
        key: randomUUID(),
        trail_id: trail.id,
        trail_revision: trail.revision,
        pipeline_id: trail.pipeline.id,
        pipeline_revision: trail.pipeline.revision,
        target_node_id: trail.pipeline.outputNodeId,
        source_asset_id: trail.source.id,
        source_revision: trail.source.revision,
        operation: trail.pipeline.outputOperation,
        operation_version: trail.pipeline.operationVersion,
        retain_output: true,
      };
      const started = await cli.execute({ kind: "start", request });
      assert.equal(started.caller, "cli");
      assert.equal(
        (await cli.execute({ kind: "start", request })).id,
        started.id,
      );
      await assert.rejects(engine.startRun(request), /idempotency_conflict/);
      let status = await cli.execute({
        kind: "status",
        context,
        run_id: started.id,
      });
      const deadline = Date.now() + contract.run_ms;
      while (status.status === "queued" && Date.now() < deadline) {
        await new Promise((resolve) => setTimeout(resolve, 20));
        status = await cli.execute({
          kind: "status",
          context,
          run_id: started.id,
        });
      }
      assert.equal(
        status.status,
        "running",
        "the native worker must start before the CLI cancels its Run",
      );
      const cancelled = await cli.execute({
        kind: "cancel",
        context,
        run_id: started.id,
      });
      assert.equal(cancelled.status, "cancelled");
      assert.equal(cancelled.caller, "cli");
      assert.deepEqual(
        await cli.execute({ kind: "status", context, run_id: started.id }),
        cancelled,
      );
      assert.deepEqual(
        await cli.execute({ kind: "start", request }),
        cancelled,
      );
    }
  } finally {
    await cli.close();
    await engine.close();
    await rm(root, { recursive: true, force: true });
  }
});

test("attached client rejects forged frames and kills a disconnected peer", {
  timeout: 15000,
}, async () => {
  const { writeFile, chmod } = await import("node:fs/promises");
  const root = await mkdtemp(join(tmpdir(), "play-cli-peer-"));
  let calls = 0;
  const engine = {
    cliRead: async () => {
      calls++;
      throw new Error("unexpected_dispatch");
    },
  } as unknown as Engine;
  const context = {
    workspace_id: randomUUID(),
    exploration_id: randomUUID(),
    stage_id: randomUUID(),
  };
  try {
    for (const [name, script] of [
      [
        "forged",
        "process.stdout.write(JSON.stringify({type:'request',protocol:1,nonce:'wrong'})+'\\n');",
      ],
      ["overflow", "process.stdout.write('x'.repeat(262145));"],
      ["closed", "process.exit(0);"],
    ]) {
      const path = join(root, name as string);
      await writeFile(path, `#!${process.execPath}\n${script}\n`);
      await chmod(path, 0o700);
      const cli = new Cli(path, engine);
      await assert.rejects(
        cli.execute({
          kind: "asset",
          context,
          asset_id: randomUUID(),
          revision: 1,
        }),
        /invalid_response|output_limit|transport_closed/,
      );
      await cli.close();
    }
    const hanging = join(root, "hanging");
    await writeFile(
      hanging,
      `#!${process.execPath}\nsetInterval(()=>{},1000);\n`,
    );
    await chmod(hanging, 0o700);
    const cli = new Cli(hanging, engine);
    const intent = {
      kind: "asset" as const,
      context,
      asset_id: randomUUID(),
      revision: 1,
    };
    const pending = assert.rejects(cli.execute(intent));
    await assert.rejects(cli.execute(intent), /busy/);
    await cli.close();
    await pending;
    await assert.rejects(cli.execute(intent), /cli_stopped/);
    assert.equal(calls, 0);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
