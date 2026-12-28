use gpui::{IntoElement, ParentElement};
use ui::{List, ListBulletItem, prelude::*};

/// Centralized definitions for Wolinet AI plans
pub struct PlanDefinitions;

impl PlanDefinitions {
    pub fn free_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new(
                "Instant access to Wolinet AI models & autonomous engineering",
            ))
            .child(ListBulletItem::new(
                "Flexible upgrades anytime via WolinetPesa",
            ))
    }

    pub fn sign_in_upsell(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("One-click sign-in with your WolID account"))
            .child(ListBulletItem::new(
                "Automatic access to Wolinet AI models & intelligent project memory",
            ))
            .child(ListBulletItem::new("Upgrade to PRO plans anytime on WolinetPesa"))
    }

    pub fn pro_trial(&self, period: bool) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Access to Wolinet AI PRO models"))
            .child(ListBulletItem::new("Unlimited edit predictions"))
            .when(period, |this| {
                this.child(ListBulletItem::new(
                    "14 days from trial start, no credit card required",
                ))
            })
    }

    pub fn pro_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Full access to flagship Wolinet AI PRO models"))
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
            .child(ListBulletItem::new("Priority Wolinet AI access & flagship PRO models"))
    }

    pub fn student_plan(&self) -> impl IntoElement {
        List::new()
            .child(ListBulletItem::new("Unlimited edit predictions"))
            .child(ListBulletItem::new("Access to Wolinet AI student & PRO models"))
            .child(ListBulletItem::new(
                "Optional credit packs via WolinetPesa",
            ))
    }
}
