import { createAvatarDataUri } from "inkfolk";

const portraits = new Map<string, string>();

export function PersonAvatar({ seed }: { seed: string }) {
  const normalized = seed.trim().toLowerCase().slice(0, 128);
  let src = portraits.get(normalized);
  if (normalized && !src) {
    try {
      src = createAvatarDataUri({ style: "folk", seed: normalized, size: 96, motion: false });
      portraits.set(normalized, src);
    } catch { /* Keep the existing initial fallback. */ }
  }
  return (
    <span className="relative flex h-6 w-6 shrink-0 items-center justify-center overflow-hidden rounded-full bg-[var(--accent)] text-xs font-bold text-[var(--accent-ink,#14120F)]" aria-hidden="true">
      {normalized.slice(0, 1).toUpperCase()}
      {src ? <img src={src} alt="" className="absolute inset-0 h-full w-full object-cover" onError={(event) => { event.currentTarget.style.display = "none"; }} /> : null}
    </span>
  );
}
