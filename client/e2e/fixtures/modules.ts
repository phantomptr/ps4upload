import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { build, type Rolldown } from "vite";

/** One module of the app (`src/...`) with all it imports as a single script, so a test can call it
 *  in the page: the build the tests are served has no modules to import by name. */
async function bundled(src: string): Promise<string> {
  const out = (await build({
    configFile: false,
    logLevel: "error",
    build: {
      write: false,
      minify: false,
      lib: { entry: fileURLToPath(new URL(`../../${src}`, import.meta.url)), formats: ["es"], fileName: "module" },
      rolldownOptions: { output: { codeSplitting: false } },
    },
  })) as Rolldown.RolldownOutput[];
  return out[0].output[0].code;
}

/** Serves `src/lib/<name>.ts` of each name at `/__test/<name>.js`. */
export async function serveModules(page: Page, names: string[]): Promise<void> {
  for (const name of names) {
    const body = await bundled(`src/lib/${name}.ts`);
    await page.route(`**/__test/${name}.js`, (r) => r.fulfill({ contentType: "text/javascript", body }));
  }
}
