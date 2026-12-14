import { resolveViteEnvironment, resolveLucideReactEntry } from '../../../sdkwork-specs/tools/vite-runtime-profile.mjs';
import { resolveBrowserDistOutDir } from '../../../sdkwork-specs/tools/browser-dist-layout.mjs';



import path from "node:path";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig, loadEnv } from "vite";

const appRoot = path.dirname(fileURLToPath(import.meta.url));
const workspaceRoot = path.resolve(appRoot, "../..");
const membershipAppSdkEntry = path.resolve(
  workspaceRoot,
  "sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/src/index.ts",
);
const DEFAULT_GATEWAY_TARGET = "http://127.0.0.1:18096";

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, appRoot, "");
  const proxyTarget = env.VITE_SDKWORK_MEMBERSHIP_PC_APP_API_BASE_URL?.trim()
    || DEFAULT_GATEWAY_TARGET;

  return {
    plugins: [react()],
    root: appRoot,
    resolve: {
      // React must resolve to one instance: a second copy makes every hook in it read a null dispatcher.
      dedupe: ['react', 'react-dom'],
      alias: {
      },
    },
    build: {
      outDir: resolveBrowserDistOutDir(resolveViteEnvironment(mode, env)),
      sourcemap: mode !== "production",
    },
    server: {
      host: "127.0.0.1",
      port: 5186,
      proxy: {
        "/app/v3/api/memberships": {
          changeOrigin: true,
          target: proxyTarget,
        },
      },
    },
  };
});
