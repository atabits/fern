import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const pluginDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const manifestPath = path.join(pluginDir, "manifest.json");
const distEntryPath = path.join(pluginDir, "dist/index.js");
const iconPath = path.join(pluginDir, "icons/github.svg");

if (!fs.existsSync(distEntryPath)) {
  console.error("dist/index.js not found. Run `npm run build` first.");
  process.exit(1);
}

const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
const pluginId = manifest.id;
if (!pluginId || typeof pluginId !== "string") {
  console.error("manifest.json is missing a valid `id`.");
  process.exit(1);
}

function resolveFernDataDir() {
  if (process.env.FERN_DATA_DIR && process.env.FERN_DATA_DIR.trim()) {
    return path.resolve(process.env.FERN_DATA_DIR.trim());
  }
  if (process.platform === "win32") {
    const appData = process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
    return path.join(appData, "fern-tasks");
  }
  if (process.platform === "darwin") {
    return path.join(os.homedir(), "Library", "Application Support", "fern-tasks");
  }
  const xdg = process.env.XDG_DATA_HOME || path.join(os.homedir(), ".local", "share");
  return path.join(xdg, "fern-tasks");
}

const targetDir = path.join(resolveFernDataDir(), "plugins", pluginId);
fs.mkdirSync(path.join(targetDir, "dist"), { recursive: true });
fs.mkdirSync(path.join(targetDir, "icons"), { recursive: true });

fs.copyFileSync(manifestPath, path.join(targetDir, "manifest.json"));
fs.copyFileSync(distEntryPath, path.join(targetDir, "dist", "index.js"));
fs.copyFileSync(iconPath, path.join(targetDir, "icons", "github.svg"));

console.log(`Installed ${pluginId} v${manifest.version} -> ${targetDir}`);
console.log("Restart Fern or click Reload Plugins in Settings -> Plugins, then approve permissions.");
