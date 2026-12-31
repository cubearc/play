//! Local test channel for Windows and Linux directories. Do not unpack archives
//! or execute incoming files. Hash exactly the names, executable bits and bytes
//! staged under the caller's new, private destination.
import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { lstat, mkdir, open, opendir } from "node:fs/promises";
import { join } from "node:path";

export const portableLimit = 2 * 1024 * 1024 * 1024;
export async function portableTree(
  root: string,
  output?: string,
  limit = portableLimit,
) {
  const hash = createHash("sha256").update("CubeArc.Play.directory.v1\n");
  let remaining = 8192;
  let size = 0;
  async function walk(path: string, depth: number) {
    const source = join(root, path);
    if (depth > 24 || !(await lstat(source)).isDirectory())
      throw new Error("invalid_package_entry");
    const entries: string[] = [];
    for await (const entry of await opendir(source)) {
      if (--remaining < 0 || /[\\:\uFFFD]/u.test(entry.name))
        throw new Error("invalid_package_entry");
      entries.push(entry.name);
    }
    for (const name of entries.sort()) {
      const relative = path ? `${path}/${name}` : name;
      const file = join(root, relative);
      const meta = await lstat(file);
      if (meta.isDirectory()) {
        hash.update(JSON.stringify(["dir", relative]));
        if (output) await mkdir(join(output, relative), { mode: 0o700 });
        await walk(relative, depth + 1);
        continue;
      }
      if (!meta.isFile()) throw new Error("invalid_package_entry");
      if (meta.size > limit - size) throw new Error("package_size_limit");
      const executable =
        process.platform !== "win32" && (meta.mode & 0o111) !== 0;
      hash.update(JSON.stringify(["file", relative, executable, meta.size]));
      const input = await open(
        file,
        constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
      );
      try {
        const actual = await input.stat();
        if (!actual.isFile() || actual.size !== meta.size)
          throw new Error("invalid_package_entry");
        const copy = output
          ? await open(join(output, relative), "wx", executable ? 0o700 : 0o600)
          : undefined;
        try {
          let read = 0;
          for await (const part of input.createReadStream({
            autoClose: false,
          })) {
            read += part.length;
            if (read > meta.size) throw new Error("update_size_mismatch");
            hash.update(part);
            if (copy) await copy.writeFile(part);
          }
          if (read !== meta.size) throw new Error("update_interrupted");
          size += read;
        } finally {
          await copy?.close();
        }
      } finally {
        await input.close();
      }
    }
  }
  await walk("", 0);
  return { size, sha256: hash.digest("hex") };
}
