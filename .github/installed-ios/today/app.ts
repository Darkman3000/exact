import type { TypeScriptSources } from "./app.contract";

export const dayCard: TypeScriptSources["dayCard"] = count => ({
  label: count === 1 ? "Today" : "Away",
  ink: "#ff0000",
  useSafeArea: false,
});
