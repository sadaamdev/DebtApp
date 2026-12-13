use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::payments::{
    self, AllocationSuggestion, Payment, PaymentAllocationInput, PaymentInput, PaymentProfile,
};

#[tauri::command]
pub async fn payments_list(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    search: Option<String>,
    status: Option<String>,
    customer_id: Option<String>,
) -> AppResult<Vec<Payment>> {
    payments::list(db.inner(), security.inner(), search, status, customer_id).await
}

#[tauri::command]
pub async fn payment_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    payment_id: String,
) -> AppResult<PaymentProfile> {
    payments::get(db.inner(), security.inner(), &payment_id).await
}

#[tauri::command]
pub async fn payment_suggest_allocations(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    customer_id: String,
    amount_cents: i64,
    payment_date: String,
) -> AppResult<Vec<AllocationSuggestion>> {
    payments::suggest_allocations(
        db.inner(),
        security.inner(),
        &customer_id,
        amount_cents,
        &payment_date,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn payment_record(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    request_id: String,
    customer_id: String,
    payment_date: String,
    amount_cents: i64,
    method: String,
    reference: Option<String>,
    notes: Option<String>,
    allocations: Vec<PaymentAllocationInput>,
) -> AppResult<PaymentProfile> {
    payments::record(
        db.inner(),
        security.inner(),
        PaymentInput {
            request_id,
            customer_id,
            payment_date,
            amount_cents,
            method,
            reference,
            notes,
            allocations,
        },
    )
    .await
}

#[tauri::command]
pub async fn payment_reverse(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    payment_id: String,
    reason: String,
) -> AppResult<PaymentProfile> {
    payments::reverse(db.inner(), security.inner(), &payment_id, &reason).await
}
