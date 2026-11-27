use sea_orm::{ActiveModelTrait, DbErr, EntityTrait, QueryOrder, QuerySelect, Set};

use crate::entities::scan_report;
use crate::slo::TripEvent;
use crate::storage::{ScanReport, Storage};

impl From<scan_report::Model> for ScanReport {
    fn from(model: scan_report::Model) -> Self {
        Self {
            id: model.id,
            route: model.route,
            error_rate: model.error_rate,
            p95_ms: model.p95_ms,
            reason: model.reason,
            created_at: model.created_at,
        }
    }
}

impl Storage {
    pub async fn save_scan_report(&self, event: &TripEvent) -> Result<(), DbErr> {
        let active = scan_report::ActiveModel {
            route: Set(event.route.clone()),
            error_rate: Set(event.error_rate),
            p95_ms: Set(event.p95_ms),
            reason: Set(event.reason.clone()),
            ..Default::default()
        };
        active.insert(&self.db).await?;
        Ok(())
    }

    pub async fn list_scan_reports(&self, limit: u64) -> Vec<ScanReport> {
        let Ok(models) = scan_report::Entity::find()
            .order_by_desc(scan_report::Column::Id)
            .limit(limit)
            .all(&self.db)
            .await
        else {
            return Vec::new();
        };

        models.into_iter().map(ScanReport::from).collect()
    }
}
