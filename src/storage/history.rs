use sea_orm::{ActiveModelTrait, DbErr, EntityTrait, QueryOrder, QuerySelect, Set};

use crate::config::GatewayConfig;
use crate::entities::rule_history;
use crate::storage::{RuleHistoryEntry, Storage};

impl TryFrom<rule_history::Model> for RuleHistoryEntry {
    type Error = serde_json::Error;

    fn try_from(model: rule_history::Model) -> Result<Self, Self::Error> {
        let config = serde_json::from_str::<GatewayConfig>(&model.config_json)?;
        Ok(Self {
            id: model.id,
            config,
            created_at: model.created_at,
        })
    }
}

impl Storage {
    pub async fn save_config(&self, config: &GatewayConfig) -> Result<(), DbErr> {
        let json = serde_json::to_string(config)
            .map_err(|e| DbErr::Custom(format!("failed to serialize config: {e}")))?;
        let active = rule_history::ActiveModel {
            config_json: Set(json),
            ..Default::default()
        };
        active.insert(&self.db).await?;
        Ok(())
    }

    pub async fn latest_config(&self) -> Option<GatewayConfig> {
        let model = rule_history::Entity::find()
            .order_by_desc(rule_history::Column::Id)
            .one(&self.db)
            .await
            .ok()??;
        serde_json::from_str(&model.config_json).ok()
    }

    pub async fn list_history(&self, limit: u64) -> Vec<RuleHistoryEntry> {
        let Ok(models) = rule_history::Entity::find()
            .order_by_desc(rule_history::Column::Id)
            .limit(limit)
            .all(&self.db)
            .await
        else {
            return Vec::new();
        };

        models
            .into_iter()
            .filter_map(|m| RuleHistoryEntry::try_from(m).ok())
            .collect()
    }

    pub async fn get_history_entry(&self, id: i64) -> Option<RuleHistoryEntry> {
        let model = rule_history::Entity::find_by_id(id)
            .one(&self.db)
            .await
            .ok()??;
        RuleHistoryEntry::try_from(model).ok()
    }
}
