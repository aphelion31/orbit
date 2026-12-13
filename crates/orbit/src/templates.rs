//! ClickUp-style project examples & templates for Orbit Saturn.
//!
//! Provides a curated catalog (`GET /api/v1/orbit/templates`), one-click
//! transactional instantiation (`POST /api/v1/orbit/templates/apply`), and
//! idempotent example seeding (`seed_default_examples`) for fresh and existing
//! workspaces.

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::bridge::OrbitState;

#[derive(Clone, Copy)]
struct StateDef {
    name: &'static str,
    color: &'static str,
    group: &'static str,
    is_default: bool,
}

#[derive(Clone, Copy)]
struct LabelDef {
    name: &'static str,
    color: &'static str,
}

#[derive(Clone, Copy)]
struct ModuleDef {
    name: &'static str,
    description: &'static str,
    status: &'static str,
}

#[derive(Clone, Copy)]
struct IssueDef {
    name: &'static str,
    state_idx: usize,
    priority: &'static str,
    description_html: &'static str,
    description_stripped: &'static str,
    labels: &'static [usize],
    module_idx: Option<usize>,
    in_current_cycle: bool,
}

#[derive(Clone, Copy)]
struct ViewDef {
    name: &'static str,
    description: &'static str,
    layout: &'static str,
    priority_filter: Option<&'static str>,
}

#[derive(Clone, Copy)]
struct PageDef {
    name: &'static str,
    description_html: &'static str,
    description_stripped: &'static str,
}

#[derive(Clone, Copy)]
struct TemplateDef {
    id: &'static str,
    name: &'static str,
    default_identifier: &'static str,
    category: &'static str,
    accent: &'static str,
    description: &'static str,
    states: &'static [StateDef],
    labels: &'static [LabelDef],
    modules: &'static [ModuleDef],
    issues: &'static [IssueDef],
    views: &'static [ViewDef],
    pages: &'static [PageDef],
    has_sprints: bool,
}

#[derive(Serialize)]
struct TemplateSummary<'a> {
    id: &'a str,
    name: &'a str,
    default_identifier: &'a str,
    category: &'a str,
    accent: &'a str,
    description: &'a str,
    states: Vec<Value>,
    counts: Value,
}

const TEMPLATES: &[TemplateDef] = &[
    TemplateDef {
        id: "software-sprint",
        name: "Software Sprint & Bug Tracker",
        default_identifier: "SPR",
        category: "Engineering",
        accent: "#2E9B78",
        description: "ClickUp-style Agile Scrum board with Sprint backlog, Code Review, QA lane, bug labels, and sprint playbook.",
        has_sprints: true,
        states: &[
            StateDef {
                name: "Backlog",
                color: "#94A3B8",
                group: "backlog",
                is_default: true,
            },
            StateDef {
                name: "Ready for Dev",
                color: "#3B82F6",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "In Progress",
                color: "#F59E0B",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Code Review",
                color: "#8B5CF6",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "QA Testing",
                color: "#06B6D4",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Done",
                color: "#16A34A",
                group: "completed",
                is_default: false,
            },
            StateDef {
                name: "Cancelled",
                color: "#EF4444",
                group: "cancelled",
                is_default: false,
            },
        ],
        labels: &[
            LabelDef {
                name: "Bug",
                color: "#EF4444",
            },
            LabelDef {
                name: "Feature",
                color: "#2E9B78",
            },
            LabelDef {
                name: "Tech Debt",
                color: "#F59E0B",
            },
            LabelDef {
                name: "Security",
                color: "#DC2626",
            },
            LabelDef {
                name: "API",
                color: "#3B82F6",
            },
            LabelDef {
                name: "UI/UX",
                color: "#8B5CF6",
            },
        ],
        modules: &[
            ModuleDef {
                name: "Auth & OTP Security",
                description: "Email OTP, role-based access, and SuperAdmin approval gate.",
                status: "in-progress",
            },
            ModuleDef {
                name: "Omnichannel Messaging",
                description: "WhatsApp QR, Meta Cloud API, and webhook reliability.",
                status: "planned",
            },
            ModuleDef {
                name: "Performance & Infra",
                description: "Postgres indexing, Docker image tuning, and observability.",
                status: "backlog",
            },
        ],
        issues: &[
            IssueDef {
                name: "Implement 6-digit Email OTP verification on signup",
                state_idx: 5,
                priority: "high",
                description_html: "<p>Verify user email via 6-digit OTP before SuperAdmin approval.</p><ul><li>Generate cryptographically random 6-digit code</li><li>Rate-limit resend attempts (3 per 10m)</li><li>Expire OTP after 15 minutes</li></ul>",
                description_stripped: "Verify user email via 6-digit OTP before SuperAdmin approval.",
                labels: &[1, 3],
                module_idx: Some(0),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Fix mobile sidebar profile popover clipping",
                state_idx: 3,
                priority: "urgent",
                description_html: "<p>Ensure Availability, Appearance presets, and Language controls fit 375px mobile viewports without horizontal clipping.</p>",
                description_stripped: "Ensure Availability, Appearance presets, and Language controls fit 375px mobile viewports without horizontal clipping.",
                labels: &[0, 5],
                module_idx: Some(0),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Add WhatsApp QR reconnect & Cloud API upgrade flow",
                state_idx: 2,
                priority: "high",
                description_html: "<p>Allow teams to start with WhatsApp QR and upgrade in-place to Meta Cloud API without losing conversation history.</p>",
                description_stripped: "Allow teams to start with WhatsApp QR and upgrade in-place to Meta Cloud API without losing conversation history.",
                labels: &[1, 4],
                module_idx: Some(1),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Add PgBouncer / SQLx connection pool metrics",
                state_idx: 1,
                priority: "medium",
                description_html: "<p>Expose active/idle Postgres pool stats in /health diagnostics.</p>",
                description_stripped: "Expose active/idle Postgres pool stats in /health diagnostics.",
                labels: &[2, 4],
                module_idx: Some(2),
                in_current_cycle: true,
            },
            IssueDef {
                name: "QA: Verify Safari & iOS WebSocket ActionCable reconnect",
                state_idx: 4,
                priority: "medium",
                description_html: "<p>Test background tab resume on mobile Safari and verify unread counters sync automatically.</p>",
                description_stripped: "Test background tab resume on mobile Safari and verify unread counters sync automatically.",
                labels: &[0, 5],
                module_idx: Some(1),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Archive stale webhook retry payloads after 30 days",
                state_idx: 0,
                priority: "low",
                description_html: "<p>Scheduled cleanup job to keep pulsar_events compact.</p>",
                description_stripped: "Scheduled cleanup job to keep pulsar_events compact.",
                labels: &[2],
                module_idx: Some(2),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Audit CSP & frame-ancestors headers for /pulsar/widget",
                state_idx: 1,
                priority: "high",
                description_html: "<p>Ensure embedded live-chat widget works cleanly on customer domains while main app enforces SAMEORIGIN.</p>",
                description_stripped: "Ensure embedded live-chat widget works cleanly on customer domains while main app enforces SAMEORIGIN.",
                labels: &[3],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Dark mode contrast pass on Kanban state badges",
                state_idx: 2,
                priority: "low",
                description_html: "<p>Verify WCAG AA contrast across all 7 sprint states in dark mode.</p>",
                description_stripped: "Verify WCAG AA contrast across all 7 sprint states in dark mode.",
                labels: &[5],
                module_idx: Some(2),
                in_current_cycle: true,
            },
        ],
        views: &[
            ViewDef {
                name: "Sprint Kanban Board",
                description: "Active sprint grouped by workflow state",
                layout: "kanban",
                priority_filter: None,
            },
            ViewDef {
                name: "Urgent & Blockers",
                description: "High-visibility urgent tasks",
                layout: "list",
                priority_filter: Some("urgent"),
            },
            ViewDef {
                name: "All Backlog Items",
                description: "Full sprint & backlog table",
                layout: "list",
                priority_filter: None,
            },
        ],
        pages: &[PageDef {
            name: "Sprint Playbook & Definition of Done",
            description_html: "<h1>Sprint Playbook</h1><p>Use this space like ClickUp Sprints: move cards from <strong>Ready for Dev</strong> → <strong>In Progress</strong> → <strong>Code Review</strong> → <strong>QA Testing</strong> → <strong>Done</strong>.</p><h2>Definition of Done</h2><ul><li>Unit tests &amp; smoke checks pass</li><li>Reviewed by 1 peer</li><li>Verified on staging/production</li></ul>",
            description_stripped: "Sprint Playbook: move cards across Ready for Dev, In Progress, Code Review, QA Testing, Done.",
        }],
    },
    TemplateDef {
        id: "product-roadmap",
        name: "Product Launch & Roadmap",
        default_identifier: "PRD",
        category: "Product",
        accent: "#4F46E5",
        description: "End-to-end product discovery, spec review, engineering build, beta launch, and GTM readiness.",
        has_sprints: true,
        states: &[
            StateDef {
                name: "Ideas & Discovery",
                color: "#94A3B8",
                group: "backlog",
                is_default: true,
            },
            StateDef {
                name: "Spec & Design",
                color: "#8B5CF6",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "Planned",
                color: "#3B82F6",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "Building",
                color: "#F59E0B",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Beta Launch",
                color: "#06B6D4",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Shipped",
                color: "#16A34A",
                group: "completed",
                is_default: false,
            },
        ],
        labels: &[
            LabelDef {
                name: "Q4 Priority",
                color: "#4F46E5",
            },
            LabelDef {
                name: "Customer Request",
                color: "#2E9B78",
            },
            LabelDef {
                name: "Design",
                color: "#EC4899",
            },
            LabelDef {
                name: "GTM",
                color: "#F59E0B",
            },
        ],
        modules: &[
            ModuleDef {
                name: "Discovery & Specs",
                description: "PRDs, user interviews, and Figma prototypes.",
                status: "in-progress",
            },
            ModuleDef {
                name: "Launch Readiness",
                description: "Docs, changelog, and onboarding walkthrough.",
                status: "planned",
            },
        ],
        issues: &[
            IssueDef {
                name: "PRD: Unified Inbox + Backlog 1-Click Escalation",
                state_idx: 5,
                priority: "high",
                description_html: "<p>Allow CS agents to escalate customer bugs directly into Saturn Kanban with screenshot attachments.</p>",
                description_stripped: "Allow CS agents to escalate customer bugs directly into Saturn Kanban with screenshot attachments.",
                labels: &[0, 1],
                module_idx: Some(0),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Design ClickUp-style Template Center modal",
                state_idx: 3,
                priority: "high",
                description_html: "<p>Interactive template gallery with workflow state previews and instant workspace provisioning.</p>",
                description_stripped: "Interactive template gallery with workflow state previews and instant workspace provisioning.",
                labels: &[0, 2],
                module_idx: Some(0),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Beta cohort feedback interviews (10 teams)",
                state_idx: 4,
                priority: "medium",
                description_html: "<p>Collect activation metrics and onboarding friction notes from beta customers.</p>",
                description_stripped: "Collect activation metrics and onboarding friction notes from beta customers.",
                labels: &[1],
                module_idx: Some(1),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Publish release notes & interactive demo video",
                state_idx: 2,
                priority: "medium",
                description_html: "<p>Record 45s walkthrough covering /pulsar/ and /saturn/ workflows.</p>",
                description_stripped: "Record 45s walkthrough covering /pulsar/ and /saturn/ workflows.",
                labels: &[3],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Explore AI auto-triage tags for incoming CS tickets",
                state_idx: 0,
                priority: "low",
                description_html: "<p>Spike on Captain AI suggesting priority & project routing.</p>",
                description_stripped: "Spike on Captain AI suggesting priority & project routing.",
                labels: &[1],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Approve pricing & enterprise SLA tiers",
                state_idx: 1,
                priority: "urgent",
                description_html: "<p>Finalize enterprise onboarding SLA and support response targets.</p>",
                description_stripped: "Finalize enterprise onboarding SLA and support response targets.",
                labels: &[0, 3],
                module_idx: Some(1),
                in_current_cycle: true,
            },
            IssueDef {
                name: "Setup telemetry dashboard for feature adoption",
                state_idx: 2,
                priority: "medium",
                description_html: "<p>Track weekly active boards, created issues, and CS->Backlog links.</p>",
                description_stripped: "Track weekly active boards, created issues, and CS->Backlog links.",
                labels: &[0],
                module_idx: Some(1),
                in_current_cycle: false,
            },
        ],
        views: &[ViewDef {
            name: "Roadmap Board",
            description: "Features organized by launch stage",
            layout: "kanban",
            priority_filter: None,
        }],
        pages: &[PageDef {
            name: "Product Launch Brief",
            description_html: "<h1>Product Launch Brief</h1><p>Track milestones from Discovery through Shipped. Link every feature card to customer feedback in Pulsar.</p>",
            description_stripped: "Product Launch Brief: Track milestones from Discovery through Shipped.",
        }],
    },
    TemplateDef {
        id: "cs-escalation",
        name: "Customer Support Escalations",
        default_identifier: "CSE",
        category: "Support",
        accent: "#0D9488",
        description: "ClickUp-style CS-to-Engineering escalation board synced with Pulsar conversations and SLA priorities.",
        has_sprints: false,
        states: &[
            StateDef {
                name: "New Ticket",
                color: "#3B82F6",
                group: "backlog",
                is_default: true,
            },
            StateDef {
                name: "Triaged",
                color: "#6366F1",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "Investigating",
                color: "#F59E0B",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Waiting Customer",
                color: "#EC4899",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Fix Deployed",
                color: "#06B6D4",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Closed",
                color: "#16A34A",
                group: "completed",
                is_default: false,
            },
        ],
        labels: &[
            LabelDef {
                name: "SLA Breach Risk",
                color: "#EF4444",
            },
            LabelDef {
                name: "VIP Customer",
                color: "#D97706",
            },
            LabelDef {
                name: "WhatsApp",
                color: "#16A34A",
            },
            LabelDef {
                name: "Billing",
                color: "#3B82F6",
            },
            LabelDef {
                name: "Workaround Ready",
                color: "#8B5CF6",
            },
        ],
        modules: &[
            ModuleDef {
                name: "Tier-2 Bug Triage",
                description: "Reproducible bugs escalated from Pulsar CS Desk.",
                status: "in-progress",
            },
            ModuleDef {
                name: "Billing & Account Ops",
                description: "Invoice, refund, and plan quota adjustments.",
                status: "planned",
            },
        ],
        issues: &[
            IssueDef {
                name: "[Example] Checkout 500 error on mobile Safari",
                state_idx: 2,
                priority: "urgent",
                description_html: "<p><strong>Reported via Pulsar WhatsApp:</strong> Customer sees HTTP 500 when tapping Pay Now.</p><ul><li>Reproduce on iOS 18</li><li>Attach HAR &amp; server trace</li><li>Post private note back to CS chat once fixed</li></ul>",
                description_stripped: "Reported via Pulsar WhatsApp: Customer sees HTTP 500 when tapping Pay Now.",
                labels: &[0, 1, 2],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "[Example] Invoice PDF missing company tax ID",
                state_idx: 1,
                priority: "high",
                description_html: "<p>Enterprise customer requested NPWP/Tax ID field on monthly PDF receipt.</p>",
                description_stripped: "Enterprise customer requested NPWP/Tax ID field on monthly PDF receipt.",
                labels: &[1, 3],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "[Example] Webhook delivery delay > 30s on custom CRM",
                state_idx: 0,
                priority: "medium",
                description_html: "<p>Inspect outbound webhook worker logs for timeout retries.</p>",
                description_stripped: "Inspect outbound webhook worker logs for timeout retries.",
                labels: &[0],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "[Example] Waiting customer confirmation on DNS CNAME",
                state_idx: 3,
                priority: "low",
                description_html: "<p>Sent verification instructions; awaiting customer DNS propagation.</p>",
                description_stripped: "Sent verification instructions; awaiting customer DNS propagation.",
                labels: &[4],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "[Example] Hotfix deployed for CSV export UTF-8 BOM",
                state_idx: 4,
                priority: "medium",
                description_html: "<p>Excel now opens Indonesian/UTF-8 characters cleanly. Confirm with requester.</p>",
                description_stripped: "Excel now opens Indonesian/UTF-8 characters cleanly. Confirm with requester.",
                labels: &[4],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "[Example] Resolved WhatsApp Cloud template sync",
                state_idx: 5,
                priority: "low",
                description_html: "<p>Synced Meta templates and verified delivery receipts.</p>",
                description_stripped: "Synced Meta templates and verified delivery receipts.",
                labels: &[2],
                module_idx: Some(0),
                in_current_cycle: false,
            },
        ],
        views: &[
            ViewDef {
                name: "Escalation Board",
                description: "Live support escalations by triage status",
                layout: "kanban",
                priority_filter: None,
            },
            ViewDef {
                name: "SLA Breach Watch",
                description: "Urgent escalations requiring immediate response",
                layout: "list",
                priority_filter: Some("urgent"),
            },
        ],
        pages: &[PageDef {
            name: "CS → Engineering Escalation SOP",
            description_html: "<h1>CS Escalation SOP</h1><p>Right-click any customer message in <strong>Pulsar CS Desk</strong> and click <em>Masukin Backlog (Orbit)</em> to create a linked card here. Status updates automatically post a private note back to the CS agent.</p>",
            description_stripped: "CS Escalation SOP: Push customer bugs from Pulsar CS Desk into this board for automatic status sync.",
        }],
    },
    TemplateDef {
        id: "marketing-campaign",
        name: "Marketing & Content Calendar",
        default_identifier: "MKT",
        category: "Marketing",
        accent: "#E11D48",
        description: "Plan social posts, product announcements, email newsletters, and launch campaigns in one visual pipeline.",
        has_sprints: false,
        states: &[
            StateDef {
                name: "Content Ideas",
                color: "#94A3B8",
                group: "backlog",
                is_default: true,
            },
            StateDef {
                name: "Briefing",
                color: "#8B5CF6",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "In Production",
                color: "#F59E0B",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Review & Legal",
                color: "#3B82F6",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Scheduled",
                color: "#06B6D4",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Published",
                color: "#16A34A",
                group: "completed",
                is_default: false,
            },
        ],
        labels: &[
            LabelDef {
                name: "Social Media",
                color: "#EC4899",
            },
            LabelDef {
                name: "Blog / SEO",
                color: "#2E9B78",
            },
            LabelDef {
                name: "Video",
                color: "#F59E0B",
            },
            LabelDef {
                name: "Newsletter",
                color: "#3B82F6",
            },
        ],
        modules: &[
            ModuleDef {
                name: "Q4 Product Launch",
                description: "Launch assets, landing page copy, and demo reels.",
                status: "in-progress",
            },
            ModuleDef {
                name: "Always-On SEO",
                description: "Weekly tutorials and customer case studies.",
                status: "planned",
            },
        ],
        issues: &[
            IssueDef {
                name: "Launch Thread: Dual WhatsApp QR + Cloud API in Orbit",
                state_idx: 2,
                priority: "high",
                description_html: "<p>Highlight anti-ban guardrails and zero-downtime upgrade to Meta Cloud API.</p>",
                description_stripped: "Highlight anti-ban guardrails and zero-downtime upgrade to Meta Cloud API.",
                labels: &[0, 2],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Case Study: Cutting CS response time by 45%",
                state_idx: 3,
                priority: "medium",
                description_html: "<p>Interview customer operations lead and draft quote cards.</p>",
                description_stripped: "Interview customer operations lead and draft quote cards.",
                labels: &[1],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Monthly Changelog Newsletter",
                state_idx: 4,
                priority: "medium",
                description_html: "<p>Summarize v1.3 release highlights for subscribers.</p>",
                description_stripped: "Summarize v1.3 release highlights for subscribers.",
                labels: &[3],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "60s Product Tour Reel (Pulsar + Saturn)",
                state_idx: 1,
                priority: "high",
                description_html: "<p>Script + screen recording in Orbit Jade theme.</p>",
                description_stripped: "Script + screen recording in Orbit Jade theme.",
                labels: &[2, 0],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Comparison Guide: Self-Hosted Support + Kanban",
                state_idx: 0,
                priority: "low",
                description_html: "<p>SEO pillar article targeting startup engineering teams.</p>",
                description_stripped: "SEO pillar article targeting startup engineering teams.",
                labels: &[1],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Welcome email drip sequence copy",
                state_idx: 5,
                priority: "medium",
                description_html: "<p>3-step onboarding tips for new workspace admins.</p>",
                description_stripped: "3-step onboarding tips for new workspace admins.",
                labels: &[3],
                module_idx: Some(0),
                in_current_cycle: false,
            },
        ],
        views: &[ViewDef {
            name: "Content Pipeline",
            description: "Kanban board from Idea to Published",
            layout: "kanban",
            priority_filter: None,
        }],
        pages: &[PageDef {
            name: "Brand Voice & Campaign Checklist",
            description_html: "<h1>Campaign Checklist</h1><ul><li>Hook &amp; clear value proposition</li><li>High-res 2x screenshot or short clip</li><li>UTM links verified before scheduling</li></ul>",
            description_stripped: "Campaign Checklist: Hook, high-res visuals, and UTM links verified.",
        }],
    },
    TemplateDef {
        id: "client-delivery",
        name: "Agency / Client Delivery",
        default_identifier: "CLD",
        category: "Operations",
        accent: "#D97706",
        description: "Manage client onboarding, deliverables, client review loops, revisions, and final handoff cleanly.",
        has_sprints: false,
        states: &[
            StateDef {
                name: "Onboarding",
                color: "#8B5CF6",
                group: "backlog",
                is_default: true,
            },
            StateDef {
                name: "To Do",
                color: "#3B82F6",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "In Progress",
                color: "#F59E0B",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Client Review",
                color: "#06B6D4",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Revisions",
                color: "#EC4899",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Delivered",
                color: "#16A34A",
                group: "completed",
                is_default: false,
            },
        ],
        labels: &[
            LabelDef {
                name: "Kickoff",
                color: "#8B5CF6",
            },
            LabelDef {
                name: "Design",
                color: "#EC4899",
            },
            LabelDef {
                name: "Development",
                color: "#2E9B78",
            },
            LabelDef {
                name: "Sign-off",
                color: "#16A34A",
            },
        ],
        modules: &[
            ModuleDef {
                name: "Phase 1 · Discovery & Wireframes",
                description: "Requirements workshop, sitemap, and Figma wireframes.",
                status: "in-progress",
            },
            ModuleDef {
                name: "Phase 2 · Build & Launch",
                description: "Implementation, UAT, and DNS cutover.",
                status: "planned",
            },
        ],
        issues: &[
            IssueDef {
                name: "Collect brand assets, domain DNS & SMTP credentials",
                state_idx: 5,
                priority: "high",
                description_html: "<p>Verify logo SVG, brand hex, and production domain access.</p>",
                description_stripped: "Verify logo SVG, brand hex, and production domain access.",
                labels: &[0],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Deliver interactive Figma prototype for stakeholder sign-off",
                state_idx: 3,
                priority: "high",
                description_html: "<p>Share Figma link and capture review comments before dev starts.</p>",
                description_stripped: "Share Figma link and capture review comments before dev starts.",
                labels: &[1, 3],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Build customer portal & WhatsApp CS integration",
                state_idx: 2,
                priority: "urgent",
                description_html: "<p>Connect production WhatsApp inbox and test end-to-end notifications.</p>",
                description_stripped: "Connect production WhatsApp inbox and test end-to-end notifications.",
                labels: &[2],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Apply copy & color revisions from review call",
                state_idx: 4,
                priority: "medium",
                description_html: "<p>Update hero headline and CTA contrast per client feedback.</p>",
                description_stripped: "Update hero headline and CTA contrast per client feedback.",
                labels: &[1],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Run pre-launch UAT checklist & performance audit",
                state_idx: 1,
                priority: "high",
                description_html: "<p>Verify mobile responsiveness, SSL, and backups.</p>",
                description_stripped: "Verify mobile responsiveness, SSL, and backups.",
                labels: &[2, 3],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Schedule kickoff call & shared Slack/WhatsApp channel",
                state_idx: 0,
                priority: "medium",
                description_html: "<p>Send calendar invite and project portal access.</p>",
                description_stripped: "Send calendar invite and project portal access.",
                labels: &[0],
                module_idx: Some(0),
                in_current_cycle: false,
            },
        ],
        views: &[ViewDef {
            name: "Client Delivery Board",
            description: "Track deliverables through Client Review & Delivery",
            layout: "kanban",
            priority_filter: None,
        }],
        pages: &[PageDef {
            name: "Client Kickoff Checklist",
            description_html: "<h1>Client Kickoff Checklist</h1><ul><li>Signed SOW &amp; deposit confirmed</li><li>Stakeholder contacts added</li><li>Weekly demo cadence booked</li></ul>",
            description_stripped: "Client Kickoff Checklist: Signed SOW, stakeholder contacts, weekly demo cadence.",
        }],
    },
    TemplateDef {
        id: "sales-crm",
        name: "Sales CRM & Deal Pipeline",
        default_identifier: "CRM",
        category: "Sales",
        accent: "#2781F6",
        description: "ClickUp-style B2B deal pipeline from New Lead, Qualification, Demo, Proposal, Negotiation to Closed Won.",
        has_sprints: false,
        states: &[
            StateDef {
                name: "New Lead",
                color: "#94A3B8",
                group: "backlog",
                is_default: true,
            },
            StateDef {
                name: "Qualified",
                color: "#3B82F6",
                group: "unstarted",
                is_default: false,
            },
            StateDef {
                name: "Demo Scheduled",
                color: "#8B5CF6",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Proposal Sent",
                color: "#F59E0B",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Negotiation",
                color: "#06B6D4",
                group: "started",
                is_default: false,
            },
            StateDef {
                name: "Closed Won",
                color: "#16A34A",
                group: "completed",
                is_default: false,
            },
            StateDef {
                name: "Closed Lost",
                color: "#EF4444",
                group: "cancelled",
                is_default: false,
            },
        ],
        labels: &[
            LabelDef {
                name: "Enterprise",
                color: "#4F46E5",
            },
            LabelDef {
                name: "SMB",
                color: "#2E9B78",
            },
            LabelDef {
                name: "Inbound WA",
                color: "#16A34A",
            },
            LabelDef {
                name: "Expansion",
                color: "#F59E0B",
            },
        ],
        modules: &[
            ModuleDef {
                name: "Inbound Leads",
                description: "Leads captured from Pulsar WhatsApp & web widget.",
                status: "in-progress",
            },
            ModuleDef {
                name: "Enterprise Renewals",
                description: "Annual contract upgrades and multi-seat expansions.",
                status: "planned",
            },
        ],
        issues: &[
            IssueDef {
                name: "PT Nusantara Logistics — 25 seats annual plan",
                state_idx: 4,
                priority: "urgent",
                description_html: "<p><strong>Deal Value:</strong> $12,000/yr</p><ul><li>Security questionnaire approved</li><li>Final redlines on MSA</li></ul>",
                description_stripped: "Deal Value: $12,000/yr. Security questionnaire approved; final redlines on MSA.",
                labels: &[0, 2],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Klinik Sehat Group — Multi-branch CS Desk",
                state_idx: 2,
                priority: "high",
                description_html: "<p>Live demo covering WhatsApp QR + Cloud API upgrade path.</p>",
                description_stripped: "Live demo covering WhatsApp QR + Cloud API upgrade path.",
                labels: &[1, 2],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "FintechPay ID — Custom SLA & Dedicated VPS",
                state_idx: 3,
                priority: "high",
                description_html: "<p>Sent annual quote with 99.9% uptime SLA and SSO.</p>",
                description_stripped: "Sent annual quote with 99.9% uptime SLA and SSO.",
                labels: &[0],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "Studio Kreatif — Add 8 Saturn seats",
                state_idx: 5,
                priority: "medium",
                description_html: "<p>Signed expansion order; hand off to Customer Success.</p>",
                description_stripped: "Signed expansion order; hand off to Customer Success.",
                labels: &[1, 3],
                module_idx: Some(1),
                in_current_cycle: false,
            },
            IssueDef {
                name: "RetailMart — Inbound WhatsApp inquiry",
                state_idx: 0,
                priority: "medium",
                description_html: "<p>Qualify team size, monthly ticket volume, and target go-live date.</p>",
                description_stripped: "Qualify team size, monthly ticket volume, and target go-live date.",
                labels: &[1, 2],
                module_idx: Some(0),
                in_current_cycle: false,
            },
            IssueDef {
                name: "EduTech Co — Discovery completed",
                state_idx: 1,
                priority: "low",
                description_html: "<p>Needs CS + Project Backlog unified login. Book technical walkthrough.</p>",
                description_stripped: "Needs CS + Project Backlog unified login. Book technical walkthrough.",
                labels: &[1],
                module_idx: Some(0),
                in_current_cycle: false,
            },
        ],
        views: &[ViewDef {
            name: "Deal Pipeline Board",
            description: "Visual CRM pipeline by deal stage",
            layout: "kanban",
            priority_filter: None,
        }],
        pages: &[PageDef {
            name: "Sales Discovery Script (MEDDIC)",
            description_html: "<h1>Sales Discovery Script</h1><ul><li>Current CS &amp; ticketing tools</li><li>Monthly WhatsApp/chat volume</li><li>Engineering escalation pain points</li><li>Target launch timeline</li></ul>",
            description_stripped: "Sales Discovery Script: current tools, chat volume, escalation pain points, timeline.",
        }],
    },
];

pub fn routes() -> Router<OrbitState> {
    Router::new()
        .route("/", get(list_templates))
        .route("/apply", post(apply_template))
}

async fn list_templates() -> Json<Value> {
    let items: Vec<TemplateSummary<'_>> = TEMPLATES
        .iter()
        .map(|t| TemplateSummary {
            id: t.id,
            name: t.name,
            default_identifier: t.default_identifier,
            category: t.category,
            accent: t.accent,
            description: t.description,
            states: t
                .states
                .iter()
                .map(|s| json!({ "name": s.name, "color": s.color, "group": s.group }))
                .collect(),
            counts: json!({
                "states": t.states.len(),
                "labels": t.labels.len(),
                "modules": t.modules.len(),
                "issues": t.issues.len(),
                "views": t.views.len(),
                "pages": t.pages.len(),
                "sprints": if t.has_sprints { 2 } else { 0 },
            }),
        })
        .collect();
    Json(json!({ "templates": items }))
}

async fn resolve_actor(st: &OrbitState, headers: &HeaderMap) -> Result<Uuid, (StatusCode, Json<Value>)> {
    if let Some(key) = saturn::session::cookie(headers, saturn::session::COOKIE) {
        if let Ok(Some(uid)) = saturn::session::load(&st.saturn, &key, false).await {
            return Ok(uid);
        }
    }

    if let (Some(tok), Some(client), Some(uid_hdr)) = (
        headers.get("access-token").and_then(|v| v.to_str().ok()),
        headers.get("client").and_then(|v| v.to_str().ok()),
        headers.get("uid").and_then(|v| v.to_str().ok()),
    ) {
        let row: Option<(Option<Value>, Option<String>)> =
            sqlx::query_as("SELECT tokens::jsonb, email FROM users WHERE uid = $1 AND provider = 'email'")
                .bind(uid_hdr)
                .fetch_optional(&st.pulsar.db)
                .await
                .map_err(|_| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": "Auth lookup failed" })),
                    )
                })?;
        if let Some((tokens, Some(email))) = row {
            if pulsar::auth::token_valid(tokens.as_ref(), client, tok) {
                if let Ok(Some(sid)) =
                    sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE lower(email) = $1 AND is_active LIMIT 1")
                        .bind(email.trim().to_lowercase())
                        .fetch_optional(&st.saturn.db)
                        .await
                {
                    return Ok(sid);
                }
            }
        }
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "Authentication required" })),
    ))
}

async fn unique_identifier(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace_id: Uuid,
    raw: &str,
) -> Result<String, sqlx::Error> {
    let base: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(5)
        .collect::<String>()
        .to_uppercase();
    let base = if base.is_empty() { "TPL".into() } else { base };

    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace_id = $1 AND identifier = $2 AND deleted_at IS NULL)",
    )
    .bind(workspace_id)
    .bind(&base)
    .fetch_one(&mut **tx)
    .await?;
    if !exists {
        return Ok(base);
    }

    let prefix: String = base.chars().take(3).collect();
    for n in 2..=99 {
        let candidate = format!("{prefix}{n}");
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace_id = $1 AND identifier = $2 AND deleted_at IS NULL)",
        )
        .bind(workspace_id)
        .bind(&candidate)
        .fetch_one(&mut **tx)
        .await?;
        if !taken {
            return Ok(candidate);
        }
    }
    Ok(format!(
        "{}{}",
        prefix,
        &Uuid::new_v4().simple().to_string()[..2].to_uppercase()
    ))
}

async fn apply_template(
    State(st): State<OrbitState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let actor_id = resolve_actor(&st, &headers).await?;
    let template_id = body["template_id"].as_str().unwrap_or("").trim();
    let tpl = TEMPLATES.iter().find(|t| t.id == template_id).ok_or_else(|| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": "Unknown template_id" })),
        )
    })?;

    let ws_slug_opt = body["workspace_slug"].as_str().map(str::trim).filter(|s| !s.is_empty());

    let ws_row = if let Some(slug) = ws_slug_opt {
        sqlx::query(
            "SELECT w.id, w.slug FROM workspaces w
             JOIN workspace_members wm ON wm.workspace_id = w.id
             WHERE w.slug = $1 AND w.deleted_at IS NULL AND wm.member_id = $2 AND wm.is_active AND wm.deleted_at IS NULL
             LIMIT 1",
        )
        .bind(slug)
        .bind(actor_id)
        .fetch_optional(&st.saturn.db)
        .await
    } else {
        sqlx::query(
            "SELECT w.id, w.slug FROM workspaces w
             JOIN workspace_members wm ON wm.workspace_id = w.id
             WHERE w.deleted_at IS NULL AND wm.member_id = $1 AND wm.is_active AND wm.deleted_at IS NULL
             ORDER BY w.created_at LIMIT 1",
        )
        .bind(actor_id)
        .fetch_optional(&st.saturn.db)
        .await
    }
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?;

    let Some(ws) = ws_row else {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Workspace not found or access denied" })),
        ));
    };
    let workspace_id: Uuid = ws.try_get("id").unwrap();
    let workspace_slug: String = ws.try_get("slug").unwrap();

    let project_name = body["project_name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(tpl.name);
    let requested_ident = body["identifier"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(tpl.default_identifier);

    let res = instantiate_template(
        &st,
        workspace_id,
        &workspace_slug,
        actor_id,
        tpl,
        project_name,
        requested_ident,
    )
    .await
    .map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
    })?;

    Ok((StatusCode::CREATED, Json(res)))
}

async fn instantiate_template(
    st: &OrbitState,
    workspace_id: Uuid,
    workspace_slug: &str,
    actor_id: Uuid,
    tpl: &TemplateDef,
    project_name: &str,
    requested_ident: &str,
) -> anyhow::Result<Value> {
    let mut tx = st.saturn.db.begin().await?;
    let identifier = unique_identifier(&mut tx, workspace_id, requested_ident).await?;

    let project_id: Uuid = sqlx::query_scalar(
        "INSERT INTO projects (name, identifier, description, workspace_id, created_by_id, updated_by_id,
                               network, cycle_view, module_view, issue_views_view, page_view, intake_view, timezone)
         VALUES ($1, $2, $3, $4, $5, $5, 2, $6, true, true, true, true, 'UTC') RETURNING id",
    )
    .bind(project_name)
    .bind(&identifier)
    .bind(tpl.description)
    .bind(workspace_id)
    .bind(actor_id)
    .bind(tpl.has_sprints)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO project_identifiers (name, project_id, workspace_id, created_by_id, updated_by_id)
         VALUES ($1, $2, $3, $4, $4)",
    )
    .bind(&identifier)
    .bind(project_id)
    .bind(workspace_id)
    .bind(actor_id)
    .execute(&mut *tx)
    .await?;

    let members: Vec<(Uuid, i16)> = sqlx::query_as(
        "SELECT member_id, role FROM workspace_members WHERE workspace_id = $1 AND deleted_at IS NULL AND is_active",
    )
    .bind(workspace_id)
    .fetch_all(&mut *tx)
    .await?;

    for (member_id, role) in &members {
        sqlx::query(
            "INSERT INTO project_members (workspace_id, project_id, member_id, role, created_by_id)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(workspace_id)
        .bind(project_id)
        .bind(member_id)
        .bind(role)
        .bind(actor_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO project_user_properties (workspace_id, project_id, user_id, created_by_id, updated_by_id,
                display_filters, display_properties)
             VALUES ($1, $2, $3, $4, $4, $5, $6)",
        )
        .bind(workspace_id)
        .bind(project_id)
        .bind(member_id)
        .bind(actor_id)
        .bind(json!({
            "layout": "kanban",
            "calendar": { "layout": "month", "show_weekends": false },
            "group_by": "state",
            "order_by": "sort_order",
            "sub_issue": true,
            "sub_group_by": null,
            "show_empty_groups": true
        }))
        .bind(json!({
            "key": true, "link": true, "cycle": tpl.has_sprints, "state": true,
            "labels": true, "modules": true, "assignee": true, "due_date": false,
            "estimate": true, "priority": true, "created_on": true, "issue_type": true,
            "start_date": false, "updated_on": true, "customer_count": true,
            "sub_issue_count": false, "attachment_count": false, "customer_request_count": true
        }))
        .execute(&mut *tx)
        .await?;
    }

    let mut state_ids = Vec::with_capacity(tpl.states.len());
    for (idx, s) in tpl.states.iter().enumerate() {
        let seq = ((idx + 1) * 10000) as f64;
        let sid: Uuid = sqlx::query_scalar(
            "INSERT INTO states (name, color, sequence, \"group\", \"default\", slug, project_id, workspace_id,
                                 created_by_id, updated_by_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9) RETURNING id",
        )
        .bind(s.name)
        .bind(s.color)
        .bind(seq)
        .bind(s.group)
        .bind(s.is_default)
        .bind(saturn::states::slugify(s.name))
        .bind(project_id)
        .bind(workspace_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;
        state_ids.push(sid);
    }

    let mut label_ids = Vec::with_capacity(tpl.labels.len());
    for (idx, l) in tpl.labels.iter().enumerate() {
        let sort = ((idx + 1) * 10000) as f64;
        let lid: Uuid = sqlx::query_scalar(
            "INSERT INTO labels (name, color, sort_order, project_id, workspace_id, created_by_id, updated_by_id)
             VALUES ($1, $2, $3, $4, $5, $6, $6) RETURNING id",
        )
        .bind(l.name)
        .bind(l.color)
        .bind(sort)
        .bind(project_id)
        .bind(workspace_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;
        label_ids.push(lid);
    }

    let current_cycle_id = if tpl.has_sprints {
        let now = chrono::Utc::now();
        let c1: Uuid = sqlx::query_scalar(
            "INSERT INTO cycles (name, start_date, end_date, project_id, workspace_id, created_by_id, owned_by_id, updated_by_id)
             VALUES ('Sprint 1 (Active)', $1, $2, $3, $4, $5, $5, $5) RETURNING id",
        )
        .bind(now)
        .bind(now + chrono::Duration::days(14))
        .bind(project_id)
        .bind(workspace_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;
        let next_start = now + chrono::Duration::days(15);
        sqlx::query(
            "INSERT INTO cycles (name, start_date, end_date, project_id, workspace_id, created_by_id, owned_by_id, updated_by_id)
             VALUES ('Sprint 2 (Upcoming)', $1, $2, $3, $4, $5, $5, $5)",
        )
        .bind(next_start)
        .bind(next_start + chrono::Duration::days(14))
        .bind(project_id)
        .bind(workspace_id)
        .bind(actor_id)
        .execute(&mut *tx)
        .await?;
        Some(c1)
    } else {
        None
    };

    let mut module_ids = Vec::with_capacity(tpl.modules.len());
    for (idx, m) in tpl.modules.iter().enumerate() {
        let start = chrono::Utc::now().date_naive() + chrono::Duration::days(idx as i64 * 2);
        let target = start + chrono::Duration::days(14);
        let mid: Uuid = sqlx::query_scalar(
            "INSERT INTO modules (name, description, status, sort_order, start_date, target_date, project_id, workspace_id,
                                  created_by_id, updated_by_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9) RETURNING id",
        )
        .bind(m.name)
        .bind(m.description)
        .bind(m.status)
        .bind((idx + 1) as f64 * 10000.0)
        .bind(start)
        .bind(target)
        .bind(project_id)
        .bind(workspace_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;
        module_ids.push(mid);
    }

    for (idx, item) in tpl.issues.iter().enumerate() {
        let seq_id = (idx + 1) as i32;
        let state_id = state_ids[item.state_idx.min(state_ids.len() - 1)];
        let sort_order = ((idx + 1) * 10000) as f64;
        let issue_id: Uuid = sqlx::query_scalar(
            "INSERT INTO issues (name, project_id, workspace_id, state_id, sequence_id, created_by_id, updated_by_id,
                                 description_html, description_stripped, priority, sort_order)
             VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $8, $9, $10) RETURNING id",
        )
        .bind(item.name)
        .bind(project_id)
        .bind(workspace_id)
        .bind(state_id)
        .bind(seq_id)
        .bind(actor_id)
        .bind(item.description_html)
        .bind(item.description_stripped)
        .bind(item.priority)
        .bind(sort_order)
        .fetch_one(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO issue_sequences (sequence, project_id, workspace_id, issue_id, created_by_id, updated_by_id)
             VALUES ($1, $2, $3, $4, $5, $5)",
        )
        .bind(i64::from(seq_id))
        .bind(project_id)
        .bind(workspace_id)
        .bind(issue_id)
        .bind(actor_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO issue_activities (project_id, workspace_id, issue_id, actor_id, verb, field, comment, epoch, created_by_id, updated_by_id)
             VALUES ($1, $2, $3, $4, 'created', NULL, 'created from Orbit template', extract(epoch from now()), $4, $4)",
        )
        .bind(project_id)
        .bind(workspace_id)
        .bind(issue_id)
        .bind(actor_id)
        .execute(&mut *tx)
        .await?;

        for &li in item.labels {
            if let Some(&lid) = label_ids.get(li) {
                sqlx::query(
                    "INSERT INTO issue_labels (issue_id, label_id, project_id, workspace_id, created_by_id, updated_by_id)
                     VALUES ($1, $2, $3, $4, $5, $5)",
                )
                .bind(issue_id)
                .bind(lid)
                .bind(project_id)
                .bind(workspace_id)
                .bind(actor_id)
                .execute(&mut *tx)
                .await?;
            }
        }
        if item.in_current_cycle
            && let Some(cid) = current_cycle_id
        {
            sqlx::query(
                "INSERT INTO cycle_issues (issue_id, cycle_id, project_id, workspace_id, created_by_id, updated_by_id)
                 VALUES ($1, $2, $3, $4, $5, $5)",
            )
            .bind(issue_id)
            .bind(cid)
            .bind(project_id)
            .bind(workspace_id)
            .bind(actor_id)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(mi) = item.module_idx
            && let Some(&mid) = module_ids.get(mi)
        {
            sqlx::query(
                "INSERT INTO module_issues (issue_id, module_id, project_id, workspace_id, created_by_id, updated_by_id)
                 VALUES ($1, $2, $3, $4, $5, $5)",
            )
            .bind(issue_id)
            .bind(mid)
            .bind(project_id)
            .bind(workspace_id)
            .bind(actor_id)
            .execute(&mut *tx)
            .await?;
        }
    }

    for (idx, v) in tpl.views.iter().enumerate() {
        let rich = match v.priority_filter {
            Some(p) => json!({ "priority__in": p }),
            None => json!({}),
        };
        sqlx::query(
            "INSERT INTO issue_views (name, description, query, filters, display_filters, display_properties, sort_order,
                                      access, project_id, workspace_id, created_by_id, updated_by_id, owned_by_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 1, $8, $9, $10, $10, $10)",
        )
        .bind(v.name)
        .bind(v.description)
        .bind(rich)
        .bind(json!({}))
        .bind(json!({
            "layout": v.layout,
            "calendar": { "layout": "month", "show_weekends": false },
            "group_by": "state",
            "order_by": "sort_order",
            "sub_issue": true,
            "sub_group_by": null,
            "show_empty_groups": true
        }))
        .bind(json!({
            "key": true, "link": true, "cycle": tpl.has_sprints, "state": true,
            "labels": true, "modules": true, "assignee": true, "due_date": true,
            "estimate": true, "priority": true, "created_on": true, "issue_type": true,
            "start_date": false, "updated_on": true, "customer_count": true,
            "sub_issue_count": false, "attachment_count": false, "customer_request_count": true
        }))
        .bind(((idx + 1) * 10000) as f64)
        .bind(project_id)
        .bind(workspace_id)
        .bind(actor_id)
        .execute(&mut *tx)
        .await?;
    }

    for p in tpl.pages {
        let page_id: Uuid = sqlx::query_scalar(
            "INSERT INTO pages (name, description_html, description_stripped, access, workspace_id, is_global,
                                created_by_id, updated_by_id, owned_by_id)
             VALUES ($1, $2, $3, 0, $4, false, $5, $5, $5) RETURNING id",
        )
        .bind(p.name)
        .bind(p.description_html)
        .bind(p.description_stripped)
        .bind(workspace_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO project_pages (workspace_id, project_id, page_id, created_by_id, updated_by_id)
             VALUES ($1, $2, $3, $4, $4)",
        )
        .bind(workspace_id)
        .bind(project_id)
        .bind(page_id)
        .bind(actor_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok(json!({
        "project_id": project_id,
        "workspace_slug": workspace_slug,
        "name": project_name,
        "identifier": identifier,
        "template_id": tpl.id,
        "url": format!("/apps/saturn/{workspace_slug}/projects/{project_id}/issues"),
        "counts": {
            "states": tpl.states.len(),
            "labels": tpl.labels.len(),
            "modules": tpl.modules.len(),
            "issues": tpl.issues.len(),
            "views": tpl.views.len(),
            "pages": tpl.pages.len(),
            "sprints": if tpl.has_sprints { 2 } else { 0 },
        }
    }))
}

/// Idempotently seed ClickUp-style example Kanban projects (`SPR` + `CSE`) into the target (or first) workspace.
pub async fn seed_default_examples(st: &OrbitState, workspace_slug: Option<&str>) -> anyhow::Result<()> {
    let ws_row = if let Some(slug) = workspace_slug {
        sqlx::query("SELECT id, slug, owner_id FROM workspaces WHERE slug = $1 AND deleted_at IS NULL LIMIT 1")
            .bind(slug)
            .fetch_optional(&st.saturn.db)
            .await?
    } else {
        sqlx::query("SELECT id, slug, owner_id FROM workspaces WHERE deleted_at IS NULL ORDER BY created_at LIMIT 1")
            .fetch_optional(&st.saturn.db)
            .await?
    };
    let Some(ws) = ws_row else {
        return Ok(());
    };
    let workspace_id: Uuid = ws.try_get("id")?;
    let slug: String = ws.try_get("slug")?;
    let owner_id: Uuid = ws.try_get("owner_id")?;

    for tpl_id in ["software-sprint", "cs-escalation"] {
        let Some(tpl) = TEMPLATES.iter().find(|t| t.id == tpl_id) else {
            continue;
        };
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace_id = $1 AND identifier = $2 AND deleted_at IS NULL)",
        )
        .bind(workspace_id)
        .bind(tpl.default_identifier)
        .fetch_one(&st.saturn.db)
        .await?;
        if exists {
            continue;
        }
        let created =
            instantiate_template(st, workspace_id, &slug, owner_id, tpl, tpl.name, tpl.default_identifier).await?;
        tracing::info!(
            workspace = %slug,
            template = tpl_id,
            identifier = %created["identifier"].as_str().unwrap_or(""),
            "seeded ClickUp-style example project in Saturn"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_six_clickup_style_templates() {
        assert_eq!(TEMPLATES.len(), 6);
        for t in TEMPLATES {
            assert!(!t.states.is_empty());
            assert!(t.states.iter().any(|s| s.is_default), "{}", t.id);
            assert!(!t.issues.is_empty(), "{}", t.id);
            for i in t.issues {
                assert!(i.state_idx < t.states.len(), "{}", t.id);
            }
        }
    }
}
