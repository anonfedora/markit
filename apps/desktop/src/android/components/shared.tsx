import type { ReactNode } from "react";
import { BackIcon, CloseIcon } from "./icons";

export function TopBar({
  title,
  onBack,
  onClose,
  rightText,
  stepLabel,
}: {
  title: string;
  onBack?: () => void;
  onClose?: () => void;
  rightText?: { label: string; onClick: () => void };
  stepLabel?: string;
}) {
  return (
    <div
      style={{
        height: "calc(var(--size-top-bar) + env(safe-area-inset-top))",
        boxSizing: "border-box",
        display: "flex",
        alignItems: "center",
        gap: 8,
        padding: "env(safe-area-inset-top) var(--space-screen-padding) 0",
        flexShrink: 0,
      }}
    >
      {onBack && (
        <button
          onClick={onBack}
          aria-label="Back"
          style={{ background: "none", border: "none", color: "var(--text)", minWidth: 48, minHeight: 48 }}
        >
          <BackIcon />
        </button>
      )}
      {onClose && (
        <button
          onClick={onClose}
          aria-label="Close"
          style={{ background: "none", border: "none", color: "var(--text)", minWidth: 48, minHeight: 48 }}
        >
          <CloseIcon />
        </button>
      )}
      <span className="type-top-bar-title" style={{ flex: 1 }}>
        {title}
      </span>
      {stepLabel && (
        <span className="type-meta" style={{ color: "var(--muted)" }}>
          {stepLabel}
        </span>
      )}
      {rightText && (
        <button
          onClick={rightText.onClick}
          className="type-button-small"
          style={{ background: "none", border: "none", color: "var(--accent)", minHeight: 48 }}
        >
          {rightText.label}
        </button>
      )}
    </div>
  );
}

export function StepProgress({ fraction }: { fraction: number }) {
  return (
    <div
      style={{
        height: "var(--size-step-progress)",
        background: "var(--divider)",
        margin: "0 var(--space-screen-padding)",
        borderRadius: 2,
        flexShrink: 0,
      }}
    >
      <div
        style={{
          height: "100%",
          width: `${Math.round(fraction * 100)}%`,
          background: "var(--accent)",
          borderRadius: 2,
          transition: "width 0.2s ease",
        }}
      />
    </div>
  );
}

export function ScreenBody({ children }: { children: ReactNode }) {
  return (
    <div
      style={{
        flex: 1,
        minHeight: 0,
        overflowY: "auto",
        display: "flex",
        flexDirection: "column",
        gap: "var(--space-block-gap)",
        padding: "var(--space-block-gap) var(--space-screen-padding)",
      }}
    >
      {children}
    </div>
  );
}

export function BottomBar({ children }: { children: ReactNode }) {
  return (
    <div
      style={{
        flexShrink: 0,
        display: "flex",
        flexDirection: "column",
        gap: 8,
        padding: "12px var(--space-screen-padding) calc(12px + env(safe-area-inset-bottom))",
      }}
    >
      {children}
    </div>
  );
}

export function PrimaryButton({
  children,
  onClick,
  disabled,
}: {
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
}) {
  return (
    <button className="btn btn-primary type-button" onClick={onClick} disabled={disabled}>
      {children}
    </button>
  );
}

export function OutlineButton({
  children,
  onClick,
  disabled,
}: {
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
}) {
  return (
    <button className="btn btn-outline type-button" onClick={onClick} disabled={disabled}>
      {children}
    </button>
  );
}

export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
}: {
  options: { value: T; label: string; icon?: ReactNode }[];
  value: T;
  onChange: (v: T) => void;
}) {
  return (
    <div className="segmented" role="tablist">
      {options.map((opt) => (
        <button
          key={opt.value}
          role="tab"
          aria-pressed={value === opt.value}
          aria-selected={value === opt.value}
          onClick={() => onChange(opt.value)}
          className="type-button"
        >
          {opt.icon}
          {opt.label}
        </button>
      ))}
    </div>
  );
}

export function Card({ children, onClick }: { children: ReactNode; onClick?: () => void }) {
  const Tag = onClick ? "button" : "div";
  return (
    <Tag
      className="card"
      onClick={onClick}
      style={onClick ? { textAlign: "left", width: "100%", cursor: "pointer" } : undefined}
    >
      {children}
    </Tag>
  );
}

export function Chip({
  label,
  selected,
  onClick,
  disabled,
}: {
  label: string;
  selected: boolean;
  onClick: () => void;
  disabled?: boolean;
}) {
  return (
    <button
      className="chip type-button-small"
      aria-pressed={selected}
      onClick={onClick}
      disabled={disabled}
    >
      {label}
    </button>
  );
}

export function StatusPill({
  variant,
  label,
}: {
  variant: "success" | "running" | "queued" | "failed";
  label: string;
}) {
  return <span className={`pill type-status-pill status-pill--${variant}`}>{label}</span>;
}

export function ListRow({
  thumb,
  title,
  meta,
  trailing,
}: {
  thumb?: ReactNode;
  title: string;
  meta?: string;
  trailing?: ReactNode;
}) {
  return (
    <div
      style={{
        display: "flex",
        alignItems: "center",
        gap: "var(--space-inline-gap)",
        padding: "var(--space-row-padding-v) var(--space-row-padding-h)",
      }}
    >
      {thumb}
      <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column" }}>
        <span className="type-list-title" style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
          {title}
        </span>
        {meta && <span className="type-meta">{meta}</span>}
      </div>
      {trailing}
    </div>
  );
}

export function ConfirmDialog({
  title,
  body,
  confirmLabel,
  onConfirm,
  onDismiss,
}: {
  title: string;
  body: string;
  confirmLabel: string;
  onConfirm: () => void;
  onDismiss: () => void;
}) {
  return (
    <div
      style={{
        position: "absolute",
        inset: 0,
        background: "rgba(0,0,0,0.4)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        zIndex: 10,
      }}
      onClick={onDismiss}
    >
      <div
        className="card"
        style={{ width: "min(280px, 80%)", display: "flex", flexDirection: "column", gap: 12 }}
        onClick={(e) => e.stopPropagation()}
      >
        <h2 className="type-list-title" style={{ margin: 0 }}>
          {title}
        </h2>
        <p className="type-body" style={{ margin: 0, color: "var(--text2)" }}>
          {body}
        </p>
        <div style={{ display: "flex", justifyContent: "flex-end", gap: 16 }}>
          <button onClick={onDismiss} className="type-button" style={{ background: "none", border: "none", color: "var(--text2)" }}>
            Cancel
          </button>
          <button onClick={onConfirm} className="type-button" style={{ background: "none", border: "none", color: "var(--accent)" }}>
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}

export function LabeledSlider({
  label,
  valueLabel,
  min,
  max,
  step,
  value,
  onChange,
}: {
  label: string;
  valueLabel: string;
  min: number;
  max: number;
  step: number;
  value: number;
  onChange: (v: number) => void;
}) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
      <div style={{ display: "flex", justifyContent: "space-between" }}>
        <span className="type-label">{label}</span>
        <span className="type-label" style={{ color: "var(--text2)", fontVariantNumeric: "tabular-nums" }}>
          {valueLabel}
        </span>
      </div>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        style={{ width: "100%", accentColor: "var(--accent)" }}
        aria-label={label}
      />
    </div>
  );
}
