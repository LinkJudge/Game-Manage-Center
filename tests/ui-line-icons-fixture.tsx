/** Real shared icons at the sidebar, boundary and empty-state sizes. */
import { createRoot, type Root } from "react-dom/client";
import type { CSSProperties } from "react";
import { LineSettings, LineSave, LineTrainer, LineMod, LineExtensions, LineAbout } from "@/components/lineIcon";

const icons = [LineSettings, LineSave, LineTrainer, LineMod, LineExtensions, LineAbout];
const labels = ["通用", "存档", "修改器", "MOD", "扩展", "关于"];

function Samples() {
  return <section className="gm-app-shell" aria-label="线性图标样本" style={{ position: "fixed", inset: 0, zIndex: 40, overflow: "auto", padding: 32 }}>
    <div style={{ maxWidth: 840, margin: "auto" }}>
      <h1 style={{ fontSize: 24, marginBottom: 24 }}>线性图标 · 实际组件</h1>
      {[16, 18.4, 20, 24, 25, 32].map(size => <div key={size} data-icon-size={size} style={{ "--sample-icon-size": `${size}px`, display: "grid", gridTemplateColumns: "100px repeat(6, 1fr)", alignItems: "center", gap: 24, padding: "20px 16px", borderBottom: "1px solid var(--border)" } as CSSProperties}>
        <span className="text-muted-foreground">{size}px</span>
        {icons.map((Icon, index) => <div key={labels[index]} style={{ display: "flex", alignItems: "center", flexDirection: "column", gap: 12 }}>
          <Icon className="text-muted-foreground" />
          <span style={{ fontSize: 12 }}>{labels[index]}</span>
        </div>)}
      </div>)}
    </div>
    <style>{`#line-icons-fixture [data-icon-size] .gm-line-icon { width: var(--sample-icon-size); height: var(--sample-icon-size); }`}</style>
  </section>;
}

let root: Root | undefined;
export function mount() {
  const host = document.createElement("div"); host.id = "line-icons-fixture"; document.body.appendChild(host);
  root = createRoot(host); root.render(<Samples />);
}
export function unmount() { root?.unmount(); document.getElementById("line-icons-fixture")?.remove(); }
