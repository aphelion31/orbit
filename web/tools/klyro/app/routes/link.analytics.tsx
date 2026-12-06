import { useEffect, useState } from "react";
import { Link, useParams } from "react-router";
import { ArrowLeft } from "lucide-react";
import { AnalyticsView } from "~/components/AnalyticsView";
import { klyroApi } from "~/lib/api";
import type { KlyroLink } from "~/lib/types";

export default function LinkAnalyticsPage() {
  const { linkId } = useParams();
  const [link, setLink] = useState<KlyroLink | null>(null);

  useEffect(() => {
    if (!linkId) return;
    klyroApi.getLink(linkId).then(setLink).catch(() => {});
  }, [linkId]);

  return (
    <div className="space-y-4">
      <Link
        to="/"
        className="inline-flex items-center gap-1.5 text-xs text-[var(--ink-secondary)] hover:text-[var(--ink-primary)]"
      >
        <ArrowLeft size={14} strokeWidth={1.75} />
        Back to Links
      </Link>
      <AnalyticsView
        linkId={linkId}
        heading={link ? `${link.domain}/${link.key}` : "Link Analytics"}
        subheading={link?.url}
      />
    </div>
  );
}
