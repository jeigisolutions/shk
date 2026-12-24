import type { Plugin } from "@opencode-ai/plugin";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

function resolveShkBin(): string | null {
  if (process.env.SHK_BIN) return process.env.SHK_BIN;
  const exe = process.platform === "win32" ? "shk.exe" : "shk";
  const candidates = [
    path.join(os.homedir(), ".local", "bin", exe),
    path.join(os.homedir(), ".cargo", "bin", exe),
  ];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  const pathEnv = process.env.PATH || "";
  for (const dir of pathEnv.split(path.delimiter)) {
    if (!dir || !path.isAbsolute(dir)) continue;
    const candidate = path.join(dir, exe);
    if (fs.existsSync(candidate)) return candidate;
  }
  return null;
}

const SHK_BIN = resolveShkBin();

export const ShrinkPlugin: Plugin = async () => {
  return {
    "tool.execute.before": async (input, output) => {
      if (!SHK_BIN || input.tool !== "bash") return;
      const command = output.args?.command;
      if (typeof command !== "string" || !command.trim()) return;

      try {
        const res = spawnSync(SHK_BIN, ["hook"], {
          input: JSON.stringify({
            tool_name: "Bash",
            tool_input: { command },
          }),
          encoding: "utf8",
          timeout: 2000,
        });
        if (res.status !== 0 || !res.stdout) return;
        const parsed = JSON.parse(res.stdout.trim());
        const updated = parsed?.hookSpecificOutput?.updatedInput?.command;
        if (typeof updated === "string" && updated.length > 0) {
          output.args.command = updated;
        }
      } catch {
        // Never block or break tool execution on hook error.
      }
    },
  };
};
