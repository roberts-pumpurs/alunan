# Alunan website

Use Node 24 and npm inside `site/`.

```sh
npm ci
npm run dev
```

Open the development server at `/alunan/`. The [home page](src/pages/index.astro) links to the [quickstart](../docs/start.md). The [documentation route](src/pages/docs/%5B...page%5D.astro) renders Markdown in `docs/` at build time. Relative links to another chapter stay on the site. Links to tracked Alunan files open [highlighted source](src/pages/source/%5B...file%5D.astro) with line anchors. Other source links open the repository.

Run `npm run build` to create `dist/`. The build copies the [installer](../scripts/install.sh) into the published root. The [Pages workflow](../.github/workflows/pages.yml) compares that copy to the original before deploying.
