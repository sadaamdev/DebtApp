use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::debts::{self, Debt, DebtInput, DebtProfile, DebtUpdateInput};

#[tauri::command]
pub async fn debts_list(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    search: Option<String>,
    status: Option<String>,
    due: Option<String>,
    customer_id: Option<String>,
) -> AppResult<Vec<Debt>> {
    debts::list(
        db.inner(),
        security.inner(),
        search,
        status,
        due,
        customer_id,
    )
    .await
}

#[tauri::command]
pub async fn debt_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    debt_id: String,
) -> AppResult<DebtProfile> {
    debts::get(db.inner(), security.inner(), &debt_id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn debt_create(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    customer_id: String,
    description: Option<String>,
    original_amount_cents: i64,
    debt_date: String,
    due_date: Option<String>,
    notes: Option<String>,
    guarantor_ids: Vec<String>,
) -> AppResult<Debt> {
    debts::create(
        db.inner(),
        security.inner(),
        DebtInput {
            customer_id,
            description,
            original_amount_cents,
            debt_date,
            due_date,
            notes,
            guarantor_ids,
        },
    )
    .await
}

#[tauri::command]
pub async fn debt_update(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    debt_id: String,
    description: Option<String>,
    due_date: Option<String>,
    notes: Option<String>,
    guarantor_ids: Vec<String>,
) -> AppResult<Debt> {
    debts::update(
        db.inner(),
        security.inner(),
        &debt_id,
        DebtUpdateInput {
            description,
            due_date,
            notes,
            guarantor_ids,
        },
    )
    .await
}

#[tauri::command]
pub async fn debt_correct_original(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    debt_id: String,
    new_original_amount_cents: i64,
    reason: String,
) -> AppResult<Debt> {
    debts::correct_original(
        db.inner(),
        security.inner(),
        &debt_id,
        new_original_amount_cents,
        &reason,
    )
    .await
}

#[tauri::command]
pub async fn debt_increase(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    debt_id: String,
    amount_cents: i64,
    reason: String,
) -> AppResult<Debt> {
    debts::increase(
        db.inner(),
        security.inner(),
        &debt_id,
        amount_cents,
        &reason,
    )
    .await
}

#[tauri::command]
pub async fn debt_decrease(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    debt_id: String,
    amount_cents: i64,
    reason: String,
) -> AppResult<Debt> {
    debts::decrease(
        db.inner(),
        security.inner(),
        &debt_id,
        amount_cents,
        &reason,
    )
    .await
}

#[tauri::command]
pub async fn debt_cancel(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    debt_id: String,
    reason: String,
) -> AppResult<Debt> {
    debts::cancel(db.inner(), security.inner(), &debt_id, &reason).await
}
