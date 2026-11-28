import { useRef } from "react";
import { Search, X } from "lucide-react";
import { Input } from "@/components/ui/input";
import { useI18n } from "@/i18n";

export function SearchField({ value, onValueChange, placeholder }: {
  value: string;
  onValueChange: (value: string) => void;
  placeholder: string;
}) {
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  return (
    <div className="relative max-w-md flex-1">
      <Search className="pointer-events-none absolute left-2.5 top-2.5 size-4 text-muted-foreground" />
      <Input
        ref={input}
        value={value}
        onChange={(event) => onValueChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || event.nativeEvent.isComposing || event.keyCode === 229) return;
          event.preventDefault();
          event.stopPropagation();
          onValueChange("");
          input.current?.blur();
        }}
        placeholder={placeholder}
        className="pl-8 pr-9"
      />
      {value && (
        <button
          type="button"
          aria-label={t("common.clearSearch")}
          title={t("common.clearSearch")}
          onClick={() => { onValueChange(""); input.current?.focus(); }}
          className="absolute right-1 top-1 grid size-7 place-items-center rounded-lg text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
        >
          <X className="size-3.5" />
        </button>
      )}
    </div>
  );
}
