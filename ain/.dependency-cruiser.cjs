/** Module boundaries: see docs/adr/0001-adopt-architecture-picks.md. */
/** @type {import('dependency-cruiser').IConfiguration} */
module.exports = {
  forbidden: [
    {
      name: "feature-public-api-only",
      comment: "A feature reaches another only through its index.ts or service.ts",
      severity: "error",
      from: { path: "^src/features/([^/]+)/" },
      to: {
        path: "^src/features/([^/]+)/",
        pathNot: ["^src/features/$1/", "^src/features/[^/]+/(index|service)\\.ts$"],
      },
    },
    {
      name: "sdk-is-a-leaf",
      comment: "The plugin SDK is a public contract: it knows neither the shell nor any feature",
      severity: "error",
      from: { path: "^src/sdk/" },
      to: { path: "^src/(shell|features)/" },
    },
    {
      name: "shell-knows-no-feature",
      comment: "Only the windows' entry points (composition roots) wire features into the shell",
      severity: "error",
      from: { path: "^src/shell/", pathNot: ["^src/shell/windows/", "\\.test\\.ts$"] },
      to: { path: "^src/features/" },
    },
    {
      name: "no-circular",
      comment: "Runtime cycles only: type-only imports vanish at compile time",
      severity: "error",
      from: {},
      to: { circular: true, viaOnly: { dependencyTypesNot: ["type-only"] } },
    },
  ],
  options: {
    tsConfig: { fileName: "tsconfig.json" },
    doNotFollow: { path: "node_modules" },
    exclude: { path: "node_modules" },
    tsPreCompilationDeps: true,
  },
};
