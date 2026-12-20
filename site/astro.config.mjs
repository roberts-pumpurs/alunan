import { defineConfig } from "astro/config";
import { copyFileSync } from "node:fs";

export default defineConfig({
  site: "https://roberts-pumpurs.github.io",
  base: "/alunan",
  trailingSlash: "always",
  integrations: [{
    name: "installer",
    hooks: {
      "astro:build:done": ({dir}) => copyFileSync("../scripts/install.sh", new URL("install.sh", dir))
    }
  }]
});
