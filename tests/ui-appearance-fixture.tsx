/** Isolated controls for keyboard/state/appearance checks. No real IPC writes. */
import { useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Progress } from "@/components/ui/progress";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { RowMenu } from "@/components/rowMenu";
import { Folder, Trash2 } from "lucide-react";

function Samples() {
  const [enabled, setEnabled] = useState(false);
  const [choice, setChoice] = useState("auto");
  const [menu, setMenu] = useState(false);
  const [selected, setSelected] = useState("");
  return <section className="gm-app-shell" aria-label="外观控件样本" style={{ position: "fixed", inset: 0, zIndex: 40, overflow: "auto", padding: 32 }}>
    <div style={{ maxWidth: 920, margin: "auto" }}>
      <h1 style={{ fontSize: 28, marginBottom: 8 }}>组件与状态</h1>
      <p className="text-muted-foreground" style={{ marginBottom: 24 }}>测试样本 · 键盘、焦点与深浅色</p>
      <div className="grid grid-cols-2 gap-5">
        <article className="gm-preference-group border bg-card p-5">
          <h2 className="mb-5 text-base">开关与选择</h2>
          <div className="mb-4 flex items-center justify-between"><label htmlFor="sample-switch">启用自动备份</label><Switch id="sample-switch" checked={enabled} onCheckedChange={setEnabled} /></div>
          <div className="mb-4 flex items-center justify-between"><span>小尺寸开关</span><Switch size="sm" defaultChecked aria-label="小尺寸开关" /></div>
          <div className="mb-6 flex items-center justify-between"><span>不可用开关</span><Switch disabled defaultChecked aria-label="不可用开关" /></div>
          <div className="flex gap-5"><label className="flex items-center gap-2"><Checkbox aria-label="选择样本" />多选项目</label><label className="flex items-center gap-2"><Checkbox defaultChecked aria-label="已选样本" />已选择</label><label className="flex items-center gap-2"><Checkbox checked="indeterminate" aria-label="部分选择" />部分选择</label></div>
        </article>
        <article className="gm-preference-group border bg-card p-5">
          <h2 className="mb-5 text-base">输入与菜单</h2>
          <Input className="mb-4" aria-label="名称样本" placeholder="输入游戏名称" />
          <Input className="mb-4" disabled placeholder="当前不可编辑" />
          <Select value={choice} onValueChange={setChoice}><SelectTrigger className="w-full" aria-label="策略样本"><SelectValue /></SelectTrigger><SelectContent><SelectItem value="auto">自动检测</SelectItem><SelectItem value="manual">手动选择</SelectItem><SelectItem value="disabled" disabled>不可用选项</SelectItem></SelectContent></Select>
          <output className="mt-3 block text-xs text-muted-foreground" aria-label="当前策略">{choice}</output>
        </article>
        <article className="gm-preference-group border bg-card p-5">
          <h2 className="mb-5 text-base">按钮与反馈</h2>
          <div className="flex flex-wrap gap-3"><Button>立即备份</Button><Button variant="outline">选择目录</Button><Button variant="secondary">查看历史</Button><Button variant="ghost">取消</Button><Button variant="destructive">删除记录</Button><Button disabled>暂不可用</Button></div>
          <Progress className="mt-6" value={64} aria-label="已知进度" /><Progress className="mt-5" indeterminate aria-label="未知进度" />
        </article>
        <article className="gm-preference-group border bg-card p-5">
          <h2 className="mb-5 text-base">弹窗与浮层</h2>
          <div className="flex gap-3"><Dialog><DialogTrigger asChild><Button variant="outline">打开样本弹窗</Button></DialogTrigger><DialogContent><DialogTitle>样本弹窗</DialogTitle><DialogDescription>操作仍遵循原有焦点与键盘行为。</DialogDescription><Input aria-label="弹窗输入" /><DialogClose asChild><Button>完成</Button></DialogClose></DialogContent></Dialog>
          <Button variant="outline" onClick={() => setMenu(true)}>打开样本菜单</Button></div>
          <output className="mt-4 block text-xs text-muted-foreground">{selected}</output>
          {menu && <RowMenu x={560} y={480} onClose={() => setMenu(false)} items={[{ label: "打开目录样本", icon: Folder, onSelect: () => setSelected("已选择目录样本") }, { label: "删除样本", icon: Trash2, danger: true, onSelect: () => setSelected("已选择删除样本") }]} />}
        </article>
      </div>
    </div>
  </section>;
}

let root: Root | undefined;
export function mount() {
  const host = document.createElement("div"); host.id = "appearance-fixture"; document.body.appendChild(host);
  root = createRoot(host); root.render(<Samples />);
}
export function unmount() { root?.unmount(); document.getElementById("appearance-fixture")?.remove(); }
