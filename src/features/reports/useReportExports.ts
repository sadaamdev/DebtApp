import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";

import { reportsApi, type ReportData, type ReportRequest } from "./api";
import { renderReportPdf } from "./pdf";

export function useReportExports(report: ReportData | undefined, request: ReportRequest) {
  const [notice, setNotice] = useState<string | null>(null);

  const csv = useMutation({
    mutationFn: async () => {
      if (!report) {
        return null;
      }
      const path = await save({
        defaultPath: `${report.kind}.csv`,
        filters: [{ name: "CSV", extensions: ["csv"] }],
      });
      if (!path) {
        return null;
      }
      await reportsApi.exportCsv(request, path);
      return path;
    },
    onSuccess: (path) => setNotice(path ? `The CSV export was saved to ${path}.` : null),
  });

  const excel = useMutation({
    mutationFn: async () => {
      if (!report) {
        return null;
      }
      const path = await save({
        defaultPath: `${report.kind}.xlsx`,
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) {
        return null;
      }
      await reportsApi.exportExcel(request, path);
      return path;
    },
    onSuccess: (path) => setNotice(path ? `The Excel export was saved to ${path}.` : null),
  });

  const pdf = useMutation({
    mutationFn: async () => {
      if (!report) {
        return null;
      }
      const path = await save({
        defaultPath: `${report.kind}.pdf`,
        filters: [{ name: "PDF", extensions: ["pdf"] }],
      });
      if (!path) {
        return null;
      }
      return reportsApi.savePdf(path, renderReportPdf(report));
    },
    onSuccess: (path) => setNotice(path ? `The PDF was saved to ${path}.` : null),
  });

  const exporting = csv.isPending || excel.isPending || pdf.isPending;

  return {
    csv,
    excel,
    pdf,
    exporting,
    canExport: Boolean(report) && !exporting,
    error: csv.error ?? excel.error ?? pdf.error,
    notice,
    clearNotice: () => setNotice(null),
  };
}
