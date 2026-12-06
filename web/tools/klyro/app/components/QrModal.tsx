import { useState } from "react";
import { Download, X } from "lucide-react";
import { klyroApi } from "~/lib/api";

export function QrModal({
  shortLink,
  onClose,
}: {
  shortLink: string;
  onClose: () => void;
}) {
  const [fg, setFg] = useState("#131312");
  const [bg, setBg] = useState("#FFFFFF");
  const [qrAttr, setQrAttr] = useState(true);
  const src = klyroApi.qrUrl(shortLink, { fg, bg, size: 360, qrAttr });

  async function downloadPng() {
    const res = await fetch(src, { credentials: "include" });
    const svgText = await res.text();
    const img = new Image();
    const blob = new Blob([svgText], { type: "image/svg+xml;charset=utf-8" });
    const objUrl = URL.createObjectURL(blob);
    img.onload = () => {
      const canvas = document.createElement("canvas");
      canvas.width = 720;
      canvas.height = 720;
      const ctx = canvas.getContext("2d");
      if (ctx) {
        ctx.fillStyle = bg;
        ctx.fillRect(0, 0, 720, 720);
        ctx.drawImage(img, 0, 0, 720, 720);
        const a = document.createElement("a");
        a.href = canvas.toDataURL("image/png");
        a.download = "klyro-qr.png";
        a.click();
      }
      URL.revokeObjectURL(objUrl);
    };
    img.src = objUrl;
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
      <div className="klyro-card w-full max-w-md p-6 shadow-xl">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-base font-semibold">QR Code</h2>
            <p className="mt-0.5 truncate font-mono text-xs text-[var(--ink-muted)]">
              {shortLink}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="flex h-8 w-8 items-center justify-center rounded-lg text-[var(--ink-secondary)] hover:bg-[var(--bg-muted)]"
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>

        <div className="my-5 flex justify-center rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-muted)] p-6">
          <img src={src} alt={`QR for ${shortLink}`} className="h-52 w-52 rounded-lg" />
        </div>

        <div className="grid grid-cols-2 gap-3">
          <label className="block text-xs text-[var(--ink-secondary)]">
            Foreground
            <div className="mt-1 flex items-center gap-2">
              <input
                type="color"
                value={fg}
                onChange={(e) => setFg(e.target.value)}
                className="h-8 w-10 cursor-pointer rounded border border-[var(--border-subtle)] bg-transparent p-0.5"
              />
              <span className="font-mono text-xs">{fg}</span>
            </div>
          </label>
          <label className="block text-xs text-[var(--ink-secondary)]">
            Background
            <div className="mt-1 flex items-center gap-2">
              <input
                type="color"
                value={bg}
                onChange={(e) => setBg(e.target.value)}
                className="h-8 w-10 cursor-pointer rounded border border-[var(--border-subtle)] bg-transparent p-0.5"
              />
              <span className="font-mono text-xs">{bg}</span>
            </div>
          </label>
        </div>

        <label className="mt-4 flex cursor-pointer items-center gap-2 text-xs text-[var(--ink-secondary)]">
          <input
            type="checkbox"
            checked={qrAttr}
            onChange={(e) => setQrAttr(e.target.checked)}
            className="h-4 w-4 accent-[var(--accent)]"
          />
          Track QR scan attribution (appends ?qr=1 internally)
        </label>

        <div className="mt-5 flex items-center justify-end gap-2">
          <a
            href={src}
            download="klyro-qr.svg"
            className="klyro-btn-secondary inline-flex h-9 items-center gap-1.5 px-3 text-xs"
          >
            <Download size={14} strokeWidth={1.75} />
            Download SVG
          </a>
          <button
            type="button"
            onClick={downloadPng}
            className="klyro-btn-primary inline-flex h-9 items-center gap-1.5 px-3.5 text-xs"
          >
            <Download size={14} strokeWidth={1.75} />
            Download PNG
          </button>
        </div>
      </div>
    </div>
  );
}
