import { useLocation } from "react-router";

export default function OrbitFloatingHub() {
  const { pathname } = useLocation();
  if (
    pathname.startsWith("/widget") ||
    pathname.startsWith("/login") ||
    pathname.startsWith("/auth/") ||
    pathname.startsWith("/installation/") ||
    pathname.startsWith("/super_admin/sign_in")
  ) {
    return null;
  }
  return (
    <a
      id="orbit-master-link"
      href="/master/"
      title="Orbit Hub"
      aria-label="Orbit Hub"
      className="fixed right-3 bottom-3 z-40 inline-flex size-[38px] items-center justify-center rounded-full border border-white/20 bg-slate-900/90 shadow-lg ring-1 ring-n-brand/30 backdrop-blur-sm transition-transform duration-150 hover:-translate-y-0.5 hover:scale-105"
    >
      <img
        src="/apps/pulsar/brand-assets/logo_thumbnail.svg"
        alt="Orbit Hub"
        className="block size-6 rounded-md"
      />
    </a>
  );
}
