use gpui::{IntoElement, ParentElement};
use ui::{List, ListBulletItem, prelude::*};

/// Centralized definitions for Wolinet AI plans (managed by WolinetPesa + Lango)
pub struct PlanDefinitions;

impl PlanDefinitions {
    pub fn free_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new(
                "Models, quotas, and access assigned dynamically by Lango",
            ))
            .child(ListBulletItem::new(
                "Zero paid fallbacks — upgrade anytime via WolinetPesa",
            ))
    }

    pub fn sign_in_upsell(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Sign in once with WolID (id.wolinet.com)"))
            .child(ListBulletItem::new(
                "Active models and quotas loaded dynamically from Lango",
            ))
            .child(ListBulletItem::new("Upgrade to PRO plans anytime on WolinetPesa"))
    }

    pub fn pro_trial(&self, period: bool) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Access to PRO models assigned via Lango"))
            .child(ListBulletItem::new("Unlimited edit predictions"))
            .when(period, |this| {
                this.child(ListBulletItem::new(
                    "14 days from trial start, no credit card required",
                ))
            })
    }

    pub fn pro_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Full access to PRO models configured in Lango"))
            .child(ListBulletItem::new("Billing, pricing & credits managed via WolinetPesa"))
            .child(ListBulletItem::new("Unlimited edit predictions"))
    }

    pub fn business_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Unlimited edit predictions"))
            .child(ListBulletItem::new("Team quotas & usage-based billing via WolinetPesa"))
    }

    pub fn vip_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Unlimited edit predictions"))
            .child(ListBulletItem::new("Priority Lango gateway access & PRO models"))
    }

    pub fn student_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Unlimited edit predictions"))
            .child(ListBulletItem::new("Access to Lango-assigned student & PRO models"))
            .child(ListBulletItem::new(
                "Optional credit packs via WolinetPesa",
            ))
    }
}
