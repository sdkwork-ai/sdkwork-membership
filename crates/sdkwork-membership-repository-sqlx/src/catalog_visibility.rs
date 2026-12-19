//! Storefront catalog visibility belongs to the workspace's single current schema.
//!
//! `membership_plan.visible_on_storefront` and `membership_catalog_visibility`
//! are part of the forward migration chain, including the fresh-install baseline.
//! Request paths assume that contract is current; they do not detect or support
//! superseded schema generations.
