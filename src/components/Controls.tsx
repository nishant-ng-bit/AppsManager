import { useLayoutEffect, useRef, type ReactNode } from "react";
const paths = {
  plus: "M12 5v14M5 12h14",
  next: "m9 6 6 6-6 6",
  close: "M6 6l12 12M6 18 18 6",
  trash: "M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6",
  lock: "M5 10h14v11H5z M8 10V7a4 4 0 1 1 8 0v3",
  update: "M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
  refresh:
    "M4 11a8 8 0 0 1 14-4l2 3m0-6v6h-6M20 14a8 8 0 0 1-14 3l-2-3m0 6v-6h6",
  check: "M4 12l5 5L20 6",
  box: "M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5m-9 5v10",
  service: "M3 7h7m4 0h7M3 17h12m4 0h2M10 4h4v6h-4zM15 14h4v6h-4z",
};
export function Icon({
  name,
  size = 17,
}: {
  name: keyof typeof paths;
  size?: number;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}
export function Search({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <label className="lookup">
      <Icon name="search" />
      <input
        type="search"
        className="search"
        placeholder={label}
        aria-label={label}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
    </label>
  );
}
export function Dialog({
  label,
  children,
  close,
  drawer = false,
  busy = false,
}: {
  label: string;
  children: ReactNode;
  close: () => void;
  drawer?: boolean;
  busy?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const d = ref.current!;
    d.showModal();
    return () => d.close();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-label={label}
      aria-modal="true"
      className={drawer ? "drawer" : "pop"}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
      onClick={(e) => {
        if (!busy && e.target === e.currentTarget) close();
      }}
    >
      {children}
    </dialog>
  );
}
