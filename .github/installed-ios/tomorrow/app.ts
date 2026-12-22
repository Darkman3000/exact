import type { TypeScriptSources } from "./app.contract";

export const dayCard: TypeScriptSources["dayCard"] = count => ({
  label: count > 0 && count < 3 ? "Today" : "Away",
  ink: "#0000ff",
  useSafeArea: true,
});
