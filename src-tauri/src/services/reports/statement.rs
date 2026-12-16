use chrono::NaiveDate;
use sqlx::Row;

use crate::db::Database;
use crate::error::{AppError, AppResult};

use super::queries::sql_date;
use super::{
    ReportColumn, ReportData, ReportRequest, StatementHeader, filters_from, money_cell, text_cell,
};

struct StatementRow {
    business_date: String,
    event_type: String,
    debt_description: Option<String>,
    balance_effect_cents: i64,
}

pub(crate) async fn statement(
    db: &Database,
    request: &ReportRequest,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<ReportData> {
    let customer_id = request
        .customer_id
        .as_deref()
        .ok_or_else(|| AppError::Validation("Choose a customer for the statement.".to_string()))?;

    let customer_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM customers WHERE id = ?")
            .bind(customer_id)
            .fetch_optional(db.pool())
            .await?;
    let customer_name =
        customer_name.ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;

    let opening_cents = match from {
        Some(from) => {
            sqlx::query_scalar(
                "SELECT COALESCE(SUM(balance_effect_cents), 0) FROM financial_events \
                 WHERE customer_id = ? AND business_date < ?",
            )
            .bind(customer_id)
            .bind(sql_date(from))
            .fetch_one(db.pool())
            .await?
        }
        None => 0,
    };

    let from_text = from.map(sql_date);
    let to_text = to.map(sql_date);
    let event_rows = sqlx::query(
        "SELECT e.business_date, e.event_type, e.balance_effect_cents, \
         d.description AS debt_description \
         FROM financial_events e JOIN debts d ON d.id = e.debt_id \
         WHERE e.customer_id = ? \
         AND (? IS NULL OR e.business_date >= ?) AND (? IS NULL OR e.business_date <= ?) \
         ORDER BY e.business_date, e.occurred_at, e.rowid",
    )
    .bind(customer_id)
    .bind(from_text.clone())
    .bind(from_text)
    .bind(to_text.clone())
    .bind(to_text)
    .fetch_all(db.pool())
    .await?;
    let rows = event_rows
        .iter()
        .map(|row| StatementRow {
            business_date: row.get("business_date"),
            event_type: row.get("event_type"),
            debt_description: row.get("debt_description"),
            balance_effect_cents: row.get("balance_effect_cents"),
        })
        .collect::<Vec<_>>();

    let mut running_cents = opening_cents;
    let cells = rows
        .iter()
        .map(|row| {
            running_cents += row.balance_effect_cents;
            vec![
                text_cell(row.business_date.clone()),
                text_cell(event_label(&row.event_type)),
                text_cell(row.debt_description.clone().unwrap_or_default()),
                money_cell(row.balance_effect_cents),
                money_cell(running_cents),
            ]
        })
        .collect::<Vec<_>>();

    let columns = vec![
        plain_column("date", "Date"),
        plain_column("event", "Event"),
        plain_column("debt", "Debt"),
        money_column("effect", "Effect"),
        money_column("balance", "Balance"),
    ];
    let effect_total: i64 = rows.iter().map(|row| row.balance_effect_cents).sum();
    let closing_cents = opening_cents + effect_total;
    let totals: Vec<Option<i64>> = vec![None, None, None, Some(effect_total), Some(closing_cents)];

    Ok(ReportData {
        kind: super::ReportKind::Statement,
        title: "Customer statement",
        columns,
        rows: cells,
        totals,
        filters: filters_from(request),
        statement: Some(StatementHeader {
            customer_name,
            opening_cents,
            closing_cents,
        }),
    })
}

fn plain_column(key: &'static str, label: &'static str) -> ReportColumn {
    ReportColumn {
        key,
        label,
        money: false,
    }
}

fn money_column(key: &'static str, label: &'static str) -> ReportColumn {
    ReportColumn {
        key,
        label,
        money: true,
    }
}

pub(crate) fn event_label(event_type: &str) -> &'static str {
    match event_type {
        "debt_created" => "Debt recorded",
        "adjustment_increase" => "Increase adjustment",
        "adjustment_decrease" => "Decrease adjustment",
        "payment_allocated" => "Payment received",
        "payment_reversed" => "Payment reversed",
        "debt_cancelled" => "Debt cancelled",
        "imported_debt" => "Imported debt",
        "imported_payment" => "Imported payment",
        _ => "Event",
    }
}
