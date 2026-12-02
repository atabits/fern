import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import * as esbuild from "esbuild";

const pluginDir = path.dirname(fileURLToPath(import.meta.url));
const repoSdkSrc = path.resolve(pluginDir, "../../sdk/fern-sdk/src");
const useRepoSdk = fs.existsSync(path.join(repoSdkSrc, "index.ts"));

const buildOptions = {
  entryPoints: [path.join(pluginDir, "src/index.tsx")],
  outfile: path.join(pluginDir, "dist/index.js"),
  bundle: true,
  format: "esm",
  target: "es2022",
  platform: "neutral",
  mainFields: ["module", "main"],
  external: ["fern", "fern:ui"],
  jsx: "automatic",
  jsxImportSource: "@fern/sdk",
  ...(useRepoSdk
    ? {
        alias: {
          "@fern/sdk": path.join(repoSdkSrc, "index.ts"),
          "@fern/sdk/jsx-runtime": path.join(repoSdkSrc, "jsx-runtime.ts"),
          "@fern/sdk/jsx-dev-runtime": path.join(repoSdkSrc, "jsx-runtime.ts"),
        },
      }
    : {}),
  logLevel: "info",
};

if (process.argv.includes("--watch")) {
  const ctx = await esbuild.context(buildOptions);
  await ctx.watch();
  console.log("Watching GitHub Workspace plugin sources...");
} else {
  const result = await esbuild.build(buildOptions);
  if (result.errors.length === 0) {
    const outStat = fs.statSync(buildOptions.outfile);
    const maxModuleBytes = 2 * 1024 * 1024;
    if (outStat.size > maxModuleBytes) {
      throw new Error(
        `Bundled dist/index.js (${outStat.size} bytes) exceeds QuickJS 2 MiB module limit (${maxModuleBytes} bytes).`,
      );
    }
    console.log(
      `Built dist/index.js (${(outStat.size / 1024).toFixed(1)} KiB)`,
    );
  }
}
