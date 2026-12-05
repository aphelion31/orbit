import { useEffect, useState } from "react";
import { Globe } from "lucide-react";

const ICON_SIZE_CLASSES = {
  sm: "h-4 w-4",
  md: "h-5 w-5",
  lg: "h-6 w-6",
} as const;

export function WebsiteFavicon({
  websiteId,
  domain,
  size = "md",
  bare = false,
  className = "",
}: {
  websiteId?: string | null;
  domain?: string | null;
  size?: keyof typeof ICON_SIZE_CLASSES;
  bare?: boolean;
  className?: string;
}) {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [websiteId, domain]);

  const iconCls = ICON_SIZE_CLASSES[size];
  const hasSource = Boolean(websiteId && domain?.trim()) && !failed;

  if (hasSource) {
    return (
      <img
        src={`/apps/venus/api/websites/${websiteId}/favicon`}
        alt=""
        loading="lazy"
        decoding="async"
        onError={() => setFailed(true)}
        className={`${iconCls} shrink-0 rounded object-contain ${className}`.trim()}
      />
    );
  }

  if (bare) {
    return <Globe className={`${iconCls} shrink-0 text-[var(--accent)] ${className}`.trim()} />;
  }

  return <Globe className={`${iconCls} shrink-0 ${className}`.trim()} />;
}
