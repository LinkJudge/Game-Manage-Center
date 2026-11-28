/**
 * 六枚自绘模块线性图标；所有位置共用相同资源。
 *
 * 为什么内联 SVG 而不是 <img>：线条用 stroke="currentColor"，
 * 只有内联到 DOM 里才能跟着主题的 color 变（浅色深灰 / 深色浅灰）。
 * <img src="x.svg"> 里的 currentColor 不生效，会固定成黑色。
 *
 * 双版本只补偿线宽，轮廓保持相同；不随尺寸添加徽标或其他细节。
 */
import settingsRaw from "@/icons/line/settings.svg?raw";
import saveRaw from "@/icons/line/save.svg?raw";
import trainerRaw from "@/icons/line/trainer.svg?raw";
import modRaw from "@/icons/line/mod.svg?raw";
import extensionsRaw from "@/icons/line/extensions.svg?raw";
import aboutRaw from "@/icons/line/about.svg?raw";
import settingsSmallRaw from "@/icons/line/small/settings.svg?raw";
import saveSmallRaw from "@/icons/line/small/save.svg?raw";
import trainerSmallRaw from "@/icons/line/small/trainer.svg?raw";
import modSmallRaw from "@/icons/line/small/mod.svg?raw";
import extensionsSmallRaw from "@/icons/line/small/extensions.svg?raw";
import aboutSmallRaw from "@/icons/line/small/about.svg?raw";

type IconName = "settings" | "save" | "trainer" | "mod" | "extensions" | "about";

const RAW: Record<IconName, string> = {
  settings: settingsRaw,
  save: saveRaw,
  trainer: trainerRaw,
  mod: modRaw,
  extensions: extensionsRaw,
  about: aboutRaw,
};

const RAW_SMALL: Record<IconName, string> = {
  settings: settingsSmallRaw,
  save: saveSmallRaw,
  trainer: trainerSmallRaw,
  mod: modSmallRaw,
  extensions: extensionsSmallRaw,
  about: aboutSmallRaw,
};

/** ≤24px 使用小尺寸线宽（侧栏18.4px、页头20px）；>24px 使用大尺寸线宽（占位32px）。 */
const SMALL_MAX_PX = 24;

function make(name: IconName) {
  return function LineIcon({ className }: { className?: string }) {
    // className 里的尺寸类（如 w-[18.4px]）无法在 SSR 前解析成像素，
    // 这里用容器查询的替代方案：直接按 CSS 变量判断不可行，改为渲染两个版本，
    // 由 CSS 按容器实际宽度显示其一（span 相互排斥）。
    return (
      <span
        data-icon-name={name}
        aria-hidden="true"
        className={["gm-line-icon", className].filter(Boolean).join(" ")}
        dangerouslySetInnerHTML={{
          __html:
            `<span class="gm-line-full">${RAW[name]}</span>` +
            `<span class="gm-line-small">${RAW_SMALL[name]}</span>`,
        }}
      />
    );
  };
}

export const LineSettings = make("settings");
export const LineSave = make("save");
export const LineTrainer = make("trainer");
export const LineMod = make("mod");
export const LineExtensions = make("extensions");
export const LineAbout = make("about");
export { SMALL_MAX_PX };
