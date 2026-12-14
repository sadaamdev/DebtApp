import { jsPDF } from "jspdf";

import type { ReceiptDocument } from "./document";

const A4_MARGIN_MM = 15;
const THERMAL_WIDTH_MM = 80;
const THERMAL_MARGIN_MM = 4;
const THERMAL_MIN_HEIGHT_MM = 120;
const MM_PER_PT = 0.3528;

export interface ReceiptPdfOutput {
  base64: string;
  widthMm: number;
  heightMm: number;
}

interface LogoBox {
  width: number;
  height: number;
}

export function renderReceiptPdf(document: ReceiptDocument): ReceiptPdfOutput {
  const doc =
    document.format === "a4"
      ? new jsPDF({ unit: "mm", format: "a4", orientation: "portrait" })
      : new jsPDF({
          unit: "mm",
          format: [THERMAL_WIDTH_MM, estimateThermalHeight(document)],
          orientation: "portrait",
        });

  if (document.format === "a4") {
    renderA4(doc, document);
  } else {
    renderThermal(doc, document);
  }

  return {
    base64: arrayBufferToBase64(doc.output("arraybuffer")),
    widthMm: doc.internal.pageSize.getWidth(),
    heightMm: doc.internal.pageSize.getHeight(),
  };
}

function renderA4(doc: jsPDF, document: ReceiptDocument) {
  const pageWidth = doc.internal.pageSize.getWidth();
  const pageHeight = doc.internal.pageSize.getHeight();
  const contentWidth = pageWidth - A4_MARGIN_MM * 2;
  let y = A4_MARGIN_MM;

  const ensureSpace = (needed: number) => {
    if (y + needed > pageHeight - A4_MARGIN_MM) {
      doc.addPage();
      y = A4_MARGIN_MM;
    }
  };

  doc.setFont("helvetica", "bold");
  doc.setFontSize(16);
  doc.setTextColor(20, 20, 20);
  doc.text(document.statusLabel, pageWidth - A4_MARGIN_MM, y + 2, { align: "right" });
  if (document.reversed) {
    doc.setFontSize(11);
    doc.setTextColor(170, 30, 30);
    doc.text("REVERSED", pageWidth - A4_MARGIN_MM, y + 8, { align: "right" });
  }

  const logo = document.header.logoDataUrl
    ? drawLogo(doc, document.header.logoDataUrl, A4_MARGIN_MM, y, 40, 20)
    : null;
  const headerX = logo ? A4_MARGIN_MM + 46 : A4_MARGIN_MM;
  const headerWidth = contentWidth - (logo ? 46 : 0) - 34;

  doc.setFontSize(15);
  doc.setTextColor(20, 20, 20);
  const companyName = document.header.companyName || "Company profile not captured";
  const companyLines = doc.splitTextToSize(companyName, headerWidth);
  let headerY = y + 4;
  for (const line of companyLines) {
    doc.text(line, headerX, headerY);
    headerY += 6;
  }

  doc.setFont("helvetica", "normal");
  doc.setFontSize(9);
  doc.setTextColor(90, 90, 90);
  if (document.header.address) {
    for (const line of doc.splitTextToSize(document.header.address, headerWidth)) {
      doc.text(line, headerX, headerY);
      headerY += 4;
    }
  }
  if (document.header.phone) {
    doc.text(document.header.phone, headerX, headerY);
    headerY += 4;
  }

  y = Math.max(headerY, logo ? y + logo.height : 0, y + 12) + 6;

  doc.setFont("helvetica", "bold");
  doc.setFontSize(16);
  doc.setTextColor(20, 20, 20);
  doc.text(document.title, A4_MARGIN_MM, y);
  y += 8;

  for (const entry of [...document.meta, ...document.customer]) {
    drawA4Field(doc, entry.label, entry.value, y, contentWidth, ensureSpace);
    y += 5.4;
  }

  y += 2;
  drawA4Rule(doc, y, contentWidth);
  y += 7;

  doc.setFont("helvetica", "bold");
  doc.setFontSize(10);
  doc.setTextColor(20, 20, 20);
  doc.text("Payment", A4_MARGIN_MM, y);
  y += 5;

  for (const entry of document.payment) {
    const labelWidth = 34;
    doc.setFont("helvetica", "normal");
    doc.setFontSize(9);
    doc.setTextColor(100, 100, 100);
    ensureSpace(6);
    doc.text(entry.label, A4_MARGIN_MM, y);
    doc.setFontSize(10);
    doc.setTextColor(20, 20, 20);
    const lines = doc.splitTextToSize(entry.value, contentWidth - labelWidth);
    for (const line of lines) {
      ensureSpace(5);
      doc.text(line, A4_MARGIN_MM + labelWidth, y);
      y += 5;
    }
  }

  y += 3;
  ensureSpace(14);
  doc.setFont("helvetica", "bold");
  doc.setFontSize(10);
  doc.text("Debts covered", A4_MARGIN_MM, y);
  y += 6;

  if (document.allocations.length === 0) {
    doc.setFont("helvetica", "normal");
    doc.setFontSize(9);
    doc.setTextColor(100, 100, 100);
    doc.text("No allocation details were captured for this payment.", A4_MARGIN_MM, y);
    y += 7;
  } else {
    drawAllocationHeader(doc, y, contentWidth);
    y += 5;
    for (const allocation of document.allocations) {
      y = drawAllocationRow(doc, allocation, y, contentWidth, pageHeight, ensureSpace);
    }
  }

  y += 5;
  ensureSpace(16);
  for (const total of document.totals) {
    doc.setFont("helvetica", "bold");
    doc.setFontSize(10);
    doc.setTextColor(20, 20, 20);
    doc.text(total.label, A4_MARGIN_MM + 85, y);
    doc.text(total.value, A4_MARGIN_MM + contentWidth, y, { align: "right" });
    y += 6;
  }

  y += 2;
  ensureSpace(8);
  doc.setFont("helvetica", "normal");
  doc.setFontSize(9);
  doc.setTextColor(90, 90, 90);
  doc.text("Administrator", A4_MARGIN_MM, y);
  doc.setTextColor(20, 20, 20);
  doc.text(document.administrator, A4_MARGIN_MM + 34, y);
  y += 8;

  if (document.reversal) {
    const reasonLines = doc.splitTextToSize(document.reversal.reason, contentWidth - 16);
    const boxHeight = 22 + reasonLines.length * 4.6;
    ensureSpace(boxHeight + 4);
    doc.setDrawColor(170, 30, 30);
    doc.setTextColor(170, 30, 30);
    doc.setLineWidth(0.4);
    doc.rect(A4_MARGIN_MM, y, contentWidth, boxHeight);
    doc.setFont("helvetica", "bold");
    doc.setFontSize(11);
    doc.text("REVERSED", A4_MARGIN_MM + 6, y + 7);
    doc.setFont("helvetica", "normal");
    doc.setFontSize(9);
    doc.text(
      `${document.reversal.date} - by ${document.reversal.administrator}`,
      A4_MARGIN_MM + 36,
      y + 7,
    );
    doc.setFontSize(9);
    let reasonY = y + 13;
    for (const line of reasonLines) {
      doc.text(line, A4_MARGIN_MM + 6, reasonY);
      reasonY += 4.6;
    }
  }
}

function drawA4Field(
  doc: jsPDF,
  label: string,
  value: string,
  y: number,
  contentWidth: number,
  ensureSpace: (needed: number) => void,
) {
  const labelWidth = 42;
  const lines = doc.splitTextToSize(value, contentWidth - labelWidth);
  ensureSpace(lines.length * 5 + 1);
  doc.setFont("helvetica", "normal");
  doc.setFontSize(9);
  doc.setTextColor(100, 100, 100);
  doc.text(label, A4_MARGIN_MM, y);
  doc.setFontSize(10);
  doc.setTextColor(20, 20, 20);
  for (const line of lines) {
    doc.text(line, A4_MARGIN_MM + labelWidth, y);
    y += 5;
  }
}

function drawA4Rule(doc: jsPDF, y: number, contentWidth: number) {
  doc.setDrawColor(210, 210, 210);
  doc.setLineWidth(0.2);
  doc.line(A4_MARGIN_MM, y, A4_MARGIN_MM + contentWidth, y);
}

function drawAllocationHeader(doc: jsPDF, y: number, contentWidth: number) {
  doc.setFont("helvetica", "bold");
  doc.setFontSize(8);
  doc.setTextColor(100, 100, 100);
  doc.text("Debt", A4_MARGIN_MM, y);
  doc.text("Amount", A4_MARGIN_MM + 116, y, { align: "right" });
  doc.text("Balance after", A4_MARGIN_MM + contentWidth, y, { align: "right" });
  drawA4Rule(doc, y + 1.5, contentWidth);
}

function drawAllocationRow(
  doc: jsPDF,
  allocation: { heading: string; date: string; amount: string; balanceAfter: string },
  y: number,
  contentWidth: number,
  pageHeight: number,
  ensureSpace: (needed: number) => void,
): number {
  const headingLines = doc.splitTextToSize(allocation.heading, 105);
  const rowHeight = Math.max(headingLines.length * 4.6 + 4.6, 10);
  ensureSpace(rowHeight + 2);
  if (y + rowHeight > pageHeight - A4_MARGIN_MM) {
    y = A4_MARGIN_MM;
  }

  doc.setFont("helvetica", "bold");
  doc.setFontSize(9.5);
  doc.setTextColor(20, 20, 20);
  let headingY = y;
  for (const line of headingLines) {
    doc.text(line, A4_MARGIN_MM, headingY);
    headingY += 4.6;
  }
  doc.setFont("helvetica", "normal");
  doc.setFontSize(8);
  doc.setTextColor(110, 110, 110);
  doc.text(allocation.date, A4_MARGIN_MM, headingY);

  doc.setFont("helvetica", "normal");
  doc.setFontSize(9.5);
  doc.setTextColor(20, 20, 20);
  doc.text(allocation.amount, A4_MARGIN_MM + 116, y, { align: "right" });
  doc.text(allocation.balanceAfter, A4_MARGIN_MM + contentWidth, y, { align: "right" });

  drawA4Rule(doc, y + rowHeight - 2, contentWidth);
  return y + rowHeight;
}

function renderThermal(doc: jsPDF, document: ReceiptDocument) {
  const pageWidth = doc.internal.pageSize.getWidth();
  const contentWidth = pageWidth - THERMAL_MARGIN_MM * 2;
  const centerX = pageWidth / 2;
  let y = THERMAL_MARGIN_MM;

  if (document.header.logoDataUrl) {
    const logo = drawLogo(doc, document.header.logoDataUrl, centerX - 15, y, 30, 14);
    if (logo) {
      y += logo.height + 2;
    }
  }

  doc.setFont("helvetica", "bold");
  doc.setFontSize(11);
  doc.setTextColor(20, 20, 20);
  doc.text(document.statusLabel, centerX, y + 3, { align: "center" });
  y += 8;
  if (document.reversed) {
    doc.setFontSize(10);
    doc.setTextColor(170, 30, 30);
    doc.text("REVERSED", centerX, y, { align: "center" });
    y += 6;
  }

  doc.setFont("helvetica", "bold");
  doc.setFontSize(12);
  doc.setTextColor(20, 20, 20);
  doc.text(document.header.companyName || "Company profile not captured", centerX, y, {
    align: "center",
    maxWidth: contentWidth,
  });
  y += 6;

  doc.setFont("helvetica", "normal");
  doc.setFontSize(8);
  doc.setTextColor(90, 90, 90);
  for (const line of [
    ...(document.header.address ? [document.header.address] : []),
    ...(document.header.phone ? [document.header.phone] : []),
  ]) {
    for (const wrapped of doc.splitTextToSize(line, contentWidth)) {
      doc.text(wrapped, centerX, y, { align: "center" });
      y += 3.6;
    }
  }

  y += 2;
  thermalRule(doc, y, contentWidth);
  y += 6;

  doc.setFont("helvetica", "bold");
  doc.setFontSize(11);
  doc.setTextColor(20, 20, 20);
  doc.text(document.title, centerX, y, { align: "center" });
  y += 7;

  for (const entry of [...document.meta, ...document.customer]) {
    y = thermalField(doc, entry.label, entry.value, y, contentWidth);
  }

  y += 1;
  thermalRule(doc, y, contentWidth);
  y += 5;

  doc.setFont("helvetica", "bold");
  doc.setFontSize(9);
  doc.setTextColor(20, 20, 20);
  doc.text("Payment", THERMAL_MARGIN_MM, y);
  y += 5;

  for (const entry of document.payment) {
    y = thermalField(doc, entry.label, entry.value, y, contentWidth);
  }

  y += 1;
  doc.setFont("helvetica", "bold");
  doc.setFontSize(9);
  doc.text("Debts covered", THERMAL_MARGIN_MM, y);
  y += 5;

  if (document.allocations.length === 0) {
    doc.setFont("helvetica", "normal");
    doc.setFontSize(8);
    doc.setTextColor(100, 100, 100);
    doc.text("No allocation details were captured for this payment.", THERMAL_MARGIN_MM, y, {
      maxWidth: contentWidth,
    });
    y += 8;
  }

  for (const allocation of document.allocations) {
    const headingLines = doc.splitTextToSize(allocation.heading, contentWidth);
    doc.setFont("helvetica", "bold");
    doc.setFontSize(8.5);
    doc.setTextColor(20, 20, 20);
    for (const line of headingLines) {
      doc.text(line, THERMAL_MARGIN_MM, y);
      y += 3.8;
    }
    doc.setFont("helvetica", "normal");
    doc.setFontSize(7.5);
    doc.setTextColor(100, 100, 100);
    doc.text(allocation.date, THERMAL_MARGIN_MM, y);
    y += 4;
    doc.setFontSize(8);
    doc.setTextColor(20, 20, 20);
    doc.text(`Paid ${allocation.amount}`, THERMAL_MARGIN_MM, y);
    doc.text(`Balance ${allocation.balanceAfter}`, THERMAL_MARGIN_MM + contentWidth, y, {
      align: "right",
    });
    y += 6;
  }

  y += 1;
  thermalRule(doc, y, contentWidth);
  y += 5;

  for (const total of document.totals) {
    const labelLines = doc.splitTextToSize(total.label, contentWidth * 0.55);
    doc.setFont("helvetica", "bold");
    doc.setFontSize(8.5);
    doc.setTextColor(20, 20, 20);
    doc.text(labelLines, THERMAL_MARGIN_MM, y);
    doc.text(total.value, THERMAL_MARGIN_MM + contentWidth, y, { align: "right" });
    y += Math.max(labelLines.length * 3.8, 4.5) + 1.5;
  }

  y += 2;
  doc.setFont("helvetica", "normal");
  doc.setFontSize(8);
  doc.setTextColor(100, 100, 100);
  doc.text("Administrator", THERMAL_MARGIN_MM, y);
  y += 3.6;
  doc.setTextColor(20, 20, 20);
  doc.text(document.administrator, THERMAL_MARGIN_MM, y, { maxWidth: contentWidth });
  y += 7;

  if (document.reversal) {
    const reasonLines = doc.splitTextToSize(document.reversal.reason, contentWidth - 4);
    const boxHeight = 15 + reasonLines.length * 4;
    doc.setDrawColor(170, 30, 30);
    doc.setTextColor(170, 30, 30);
    doc.setLineWidth(0.3);
    doc.rect(THERMAL_MARGIN_MM, y, contentWidth, boxHeight);
    doc.setFont("helvetica", "bold");
    doc.setFontSize(9);
    doc.text("REVERSED", THERMAL_MARGIN_MM + 2, y + 5);
    doc.setFont("helvetica", "normal");
    doc.setFontSize(7.5);
    doc.text(
      `${document.reversal.date} - by ${document.reversal.administrator}`,
      THERMAL_MARGIN_MM + 2,
      y + 9.5,
    );
    let reasonY = y + 14;
    for (const line of reasonLines) {
      doc.text(line, THERMAL_MARGIN_MM + 2, reasonY);
      reasonY += 4;
    }
  }
}

function thermalField(
  doc: jsPDF,
  label: string,
  value: string,
  y: number,
  contentWidth: number,
): number {
  doc.setFont("helvetica", "normal");
  doc.setFontSize(7);
  doc.setTextColor(110, 110, 110);
  doc.text(label, THERMAL_MARGIN_MM, y);
  doc.setFontSize(8.5);
  doc.setTextColor(20, 20, 20);
  const lines = doc.splitTextToSize(value, contentWidth);
  let valueY = y + 3.6;
  for (const line of lines) {
    doc.text(line, THERMAL_MARGIN_MM, valueY);
    valueY += 3.8;
  }
  return valueY + 1.4;
}

function thermalRule(doc: jsPDF, y: number, contentWidth: number) {
  doc.setDrawColor(190, 190, 190);
  doc.setLineWidth(0.2);
  doc.line(THERMAL_MARGIN_MM, y, THERMAL_MARGIN_MM + contentWidth, y);
}

function drawLogo(
  doc: jsPDF,
  dataUrl: string,
  x: number,
  y: number,
  maxWidth: number,
  maxHeight: number,
): LogoBox | null {
  try {
    const properties = doc.getImageProperties(dataUrl);
    const scale = Math.min(maxWidth / properties.width, maxHeight / properties.height);
    const width = properties.width * scale;
    const height = properties.height * scale;
    doc.addImage(dataUrl, properties.fileType, x, y, width, height);
    return { width, height };
  } catch {
    return null;
  }
}

function estimateThermalHeight(document: ReceiptDocument): number {
  const contentWidth = THERMAL_WIDTH_MM - THERMAL_MARGIN_MM * 2;
  let height = THERMAL_MARGIN_MM;

  if (document.header.logoDataUrl) {
    height += 16;
  }
  height += 8;
  if (document.reversed) {
    height += 6;
  }
  height += 7;
  height += 6;
  height += estimateLines(document.header.address, contentWidth, 8) * 3.6;
  height += estimateLines(document.header.phone, contentWidth, 8) * 3.6;
  height += 2 + 6 + 7;

  for (const entry of [...document.meta, ...document.customer]) {
    height += 3.6 + estimateLines(entry.value, contentWidth, 8.5) * 3.8 + 1.4;
  }

  height += 1 + 5 + 5;
  for (const entry of document.payment) {
    height += 3.6 + estimateLines(entry.value, contentWidth, 8.5) * 3.8 + 1.4;
  }

  height += 1 + 5 + 5;
  if (document.allocations.length === 0) {
    height += 8;
  }
  for (const allocation of document.allocations) {
    height += estimateLines(allocation.heading, contentWidth, 8.5) * 3.8 + 4 + 6;
  }

  height += 1 + 5 + 5;
  for (const total of document.totals) {
    height += estimateLines(total.label, contentWidth * 0.55, 8.5) * 3.8 + 6;
  }

  height += 2 + 3.6 + 7;
  if (document.reversal) {
    height += 15 + estimateLines(document.reversal.reason, contentWidth - 4, 7.5) * 4;
  }

  return Math.max(THERMAL_MIN_HEIGHT_MM, Math.ceil(height + THERMAL_MARGIN_MM));
}

function estimateLines(text: string | undefined, contentWidth: number, fontSize: number): number {
  if (!text) {
    return 0;
  }
  const averageCharacterWidth = fontSize * 0.55 * MM_PER_PT;
  const charactersPerLine = Math.max(1, Math.floor(contentWidth / averageCharacterWidth));
  return text
    .split("\n")
    .reduce((lines, line) => lines + Math.max(1, Math.ceil(line.length / charactersPerLine)), 0);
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
