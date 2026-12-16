/**
 * The app's one icon set: 16px line icons, 1.5 stroke, inheriting the text
 * colour. Hand-drawn to avoid pulling an icon package into a desktop bundle.
 */

import type { ReactNode } from "react";

type Props = { className?: string };

function Svg({ className, children }: Props & { children: ReactNode }) {
  return (
    <svg
      viewBox="0 0 16 16"
      width="16"
      height="16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className={className}
    >
      {children}
    </svg>
  );
}

export function Thermometer({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M6.6 3.4a1.4 1.4 0 0 1 2.8 0v6.1a2.8 2.8 0 1 1-2.8 0z" />
      <path d="M8 6.2v4.4" />
    </Svg>
  );
}

export function Battery({ className }: Props) {
  return (
    <Svg className={className}>
      <rect x="1.5" y="5" width="10" height="6" rx="1" />
      <path d="M14 7v2" />
    </Svg>
  );
}

export function Memory({ className }: Props) {
  return (
    <Svg className={className}>
      <rect x="4" y="4" width="8" height="8" rx="1" />
      <path d="M6.5 1.5v2M9.5 1.5v2M6.5 12.5v2M9.5 12.5v2M1.5 6.5h2M1.5 9.5h2M12.5 6.5h2M12.5 9.5h2" />
    </Svg>
  );
}

export function Gauge({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M2.5 12a5.5 5.5 0 1 1 11 0" />
      <path d="M8 9.5 10.8 6.2" />
      <path d="M8 11.8v.2" />
    </Svg>
  );
}

/** Capability marks shown beside a model, one per thing it is good for. */
export function Chat({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M13.5 8.5a2 2 0 0 1-2 2H7.2L4 13v-2.5h-.5a2 2 0 0 1-2-2V4.5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2z" />
    </Svg>
  );
}

export function Think({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M8 2.2 9.3 6.1 13.2 7.4 9.3 8.7 8 12.6 6.7 8.7 2.8 7.4 6.7 6.1z" />
      <path d="M12.6 11.4v2.2M11.5 12.5h2.2" />
    </Svg>
  );
}

export function Code({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="m5.6 4.8-3.1 3.2 3.1 3.2M10.4 4.8l3.1 3.2-3.1 3.2" />
    </Svg>
  );
}

export function Vision({ className }: Props) {
  return (
    <Svg className={className}>
      <rect x="1.8" y="3.2" width="12.4" height="9.6" rx="1.6" />
      <path d="m2.2 11.2 3.2-3 2.5 2.3 2-2 3.1 2.9" />
      <circle cx="10.4" cy="6.4" r="1" />
    </Svg>
  );
}

export function Tools({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M10.2 2.4a3.3 3.3 0 0 0-3.8 4.2l-3.8 3.8a1.35 1.35 0 0 0 1.9 1.9l3.8-3.8a3.3 3.3 0 0 0 4.2-3.8l-2 2-1.7-1.7z" />
    </Svg>
  );
}

export function Layers({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M8 1.8 14 5 8 8.2 2 5z" />
      <path d="m2.8 7.6 5.2 2.8 5.2-2.8" />
      <path d="m2.8 10.6 5.2 2.8 5.2-2.8" />
    </Svg>
  );
}

export function Sliders({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="M2 4.5h4M9 4.5h5M2 8h7M12 8h2M2 11.5h2M7 11.5h7" />
      <circle cx="7.5" cy="4.5" r="1.4" />
      <circle cx="10.5" cy="8" r="1.4" />
      <circle cx="5.5" cy="11.5" r="1.4" />
    </Svg>
  );
}

export function Help({ className }: Props) {
  return (
    <Svg className={className}>
      <circle cx="8" cy="8" r="6.2" />
      <path d="M6.4 6.3a1.7 1.7 0 1 1 2.6 1.5c-.6.4-1 .9-1 1.6v.2" />
      <path d="M8 11.8v.2" />
    </Svg>
  );
}

export function Chevron({ className }: Props) {
  return (
    <Svg className={className}>
      <path d="m6 3.5 4.5 4.5L6 12.5" />
    </Svg>
  );
}

const CODE = new Set([
  "html",
  "css",
  "js",
  "jsx",
  "ts",
  "tsx",
  "rs",
  "py",
  "sh",
  "sql",
  "xml",
  "ps1",
]);
const TABLE = new Set(["csv", "tsv"]);

function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return "";
  return name.slice(dot + 1).toLowerCase();
}

/** A file mark that follows the extension: code, JSON, a table, or a page. */
export function FileGlyph({ name, className }: Props & { name: string }) {
  const ext = extension(name);
  if (CODE.has(ext)) {
    return (
      <Svg className={className}>
        <path d="M6.2 4.5 3.2 8l3 3.5" />
        <path d="M9.8 4.5 12.8 8l-3 3.5" />
      </Svg>
    );
  }
  if (ext === "json") {
    return (
      <Svg className={className}>
        <path d="M6.6 3.2H4v9.6h2.6" />
        <path d="M9.4 3.2H12v9.6H9.4" />
      </Svg>
    );
  }
  if (TABLE.has(ext)) {
    return (
      <Svg className={className}>
        <rect x="2.2" y="2.8" width="11.6" height="10.4" rx="1" />
        <path d="M2.2 6.2h11.6M2.2 9.6h11.6M6.4 2.8v10.4" />
      </Svg>
    );
  }
  return (
    <Svg className={className}>
      <path d="M4 2.2h5.1L13 6.1v7.7H4z" />
      <path d="M9 2.4V6h3.8" />
      <path d="M6 9h4M6 11.2h2.6" />
    </Svg>
  );
}
