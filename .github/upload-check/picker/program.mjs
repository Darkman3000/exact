import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const load = name => import(pathToFileURL(resolve(name)).href);
const { scopeAppTarget, resolveApp, linuxBinary, bakeOutput, executableName } = await load('scripts/app.mjs');
const app = scopeAppTarget(resolveApp(process.argv[2]), { ...process.env });

async function paths() {
  if (process.platform === 'linux') {
    const { bakedPlans } = await load('scripts/agent-launch.mjs');
    const binary = linuxBinary(app);
    return { binary, assets: bakedPlans(binary, bakeOutput(app)) };
  }
  if (process.platform === 'darwin') {
    const { appleRunBinary, appleArtifacts } = await load('host/apple/build.mjs');
    const { capture, bundle } = appleArtifacts(app);
    return { binary: appleRunBinary(app), assets: [capture, bundle] };
  }
  assert.equal(process.platform, 'win32');
  const directory = join(app.dir, 'dist-windows');
  return { binary: join(directory, executableName(app) + '.exe'), assets: [directory] };
}

console.log(JSON.stringify(await paths()));
