import { jsPDF } from "jspdf";

import { formatCents } from "@/lib/money";
import type { ReportData, ReportFilters } from "./api";

const A4_MARGIN_MM = 12;
const ROW_HEIGHT_MM = 6.5;

export function renderReportPdf(report: ReportData): string {
  const doc = new jsPDF({
    unit: "mm",
    format: "a4",
    orientation: report.columns.length > 6 ? "landscape" : "portrait",
  });
  const pageWidth = doc.internal.pageSize.getWidth();
  const pageHeight = doc.internal.pageSize.getHeight();
  const contentWidth = pageWidth - A4_MARGIN_MM * 2;
  const columnWidth = contentWidth / Math.max(report.columns.length, 1);
  let y = A4_MARGIN_MM + 4;

  doc.setFont("helvetica", "bold");
  doc.setFontSize(15);
  doc.setTextColor(20, 20, 20);
  doc.text(report.title, A4_MARGIN_MM, y);
  y += 7;

  doc.setFont("helvetica", "normal");
  doc.setFontSize(9);
  doc.setTextColor(90, 90, 90);
  const filterLine = filtersLabel(report.filters);
  if (filterLine) {
    doc.text(filterLine, A4_MARGIN_MM, y);
    y += 5;
  }
  if (report.statement) {
    doc.text(`Customer: ${report.statement.customerName}`, A4_MARGIN_MM, y);
    y += 5;
    doc.text(
      `Opening: ${formatCents(report.statement.openingCents)}    Closing: ${formatCents(
        report.statement.closingCents,
      )}`,
      A4_MARGIN_MM,
      y,
    );
    y += 5;
  }
  doc.setTextColor(20, 20, 20);

  const drawHeader = () => {
    doc.setFont("helvetica", "bold");
    doc.setFontSize(8);
    report.columns.forEach((column, index) => {
      const x = A4_MARGIN_MM + index * columnWidth;
      doc.text(
        truncate(doc, column.label, columnWidth - 2),
        column.money ? x + columnWidth - 1 : x + 1,
        y,
        { align: column.money ? "right" : "left" },
      );
    });
    y += 2;
    doc.setDrawColor(150, 150, 150);
    doc.line(A4_MARGIN_MM, y, pageWidth - A4_MARGIN_MM, y);
    y += 5;
  };

  const ensureSpace = (needed: number) => {
    if (y + needed > pageHeight - A4_MARGIN_MM) {
      doc.addPage();
      y = A4_MARGIN_MM + 4;
      drawHeader();
    }
  };

  drawHeader();
  doc.setFont("helvetica", "normal");
  doc.setFontSize(8);
  for (const row of report.rows) {
    ensureSpace(ROW_HEIGHT_MM);
    row.forEach((cell, index) => {
      const column = report.columns[index];
      const text = cell.moneyCents !== null ? formatCents(cell.moneyCents) : cell.text;
      const x = A4_MARGIN_MM + index * columnWidth;
      doc.text(
        truncate(doc, text, columnWidth - 2),
        column?.money ? x + columnWidth - 1 : x + 1,
        y,
        { align: column?.money ? "right" : "left" },
      );
    });
    y += ROW_HEIGHT_MM;
  }

  ensureSpace(ROW_HEIGHT_MM + 4);
  doc.setDrawColor(120, 120, 120);
  doc.line(A4_MARGIN_MM, y - ROW_HEIGHT_MM + 2, pageWidth - A4_MARGIN_MM, y - ROW_HEIGHT_MM + 2);
  y += 4;
  doc.setFont("helvetica", "bold");
  report.columns.forEach((column, index) => {
    const total = report.totals[index];
    const text =
      index === 0
        ? "Totals"
        : total === null || total === undefined
          ? ""
          : column.money
            ? formatCents(total)
            : String(total);
    const x = A4_MARGIN_MM + index * columnWidth;
    doc.text(truncate(doc, text, columnWidth - 2), column.money ? x + columnWidth - 1 : x + 1, y, {
      align: column.money ? "right" : "left",
    });
  });

  return arrayBufferToBase64(doc.output("arraybuffer"));
}

function filtersLabel(filters: ReportFilters): string {
  const parts: string[] = [];
  if (filters.from) {
    parts.push(`From ${filters.from}`);
  }
  if (filters.to) {
    parts.push(`To ${filters.to}`);
  }
  return parts.join("   ");
}

function truncate(doc: jsPDF, text: string, width: number): string {
  if (doc.getTextWidth(text) <= width) {
    return text;
  }
  let result = text;
  while (result.length > 0 && doc.getTextWidth(`${result}...`) > width) {
    result = result.slice(0, -1);
  }
  return `${result}...`;
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = "";
  for (let index = 0; index < bytes.length; index += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(index, index + chunkSize));
  }
  return btoa(binary);
}
