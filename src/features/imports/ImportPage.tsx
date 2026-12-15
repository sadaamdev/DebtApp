import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";

import { IpcError } from "@/lib/ipc";
import {
  emptyMapping,
  importsApi,
  type ColumnMapping,
  type DateFormat,
  type ImportBatchDetail,
  type ImportInspection,
  type ImportMethod,
  type ImportPreview,
  type PreviewRequest,
} from "./api";
import { ImportHistory } from "./ImportHistory";
import { InspectStep } from "./InspectStep";
import { MappingStep } from "./MappingStep";
import { ImportResult, PreviewStep } from "./PreviewStep";

type Stage = "inspect" | "preview" | "result";

function errorMessage(error: unknown, fallback: string): string | null {
  if (error instanceof IpcError) {
    return error.message;
  }
  return error ? fallback : null;
}

function todayIsoDate(): string {
  const now = new Date();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

export function ImportPage() {
  const [stage, setStage] = useState<Stage>("inspect");
  const [path, setPath] = useState("");
  const [inspection, setInspection] = useState<ImportInspection | null>(null);
  const [method, setMethod] = useState<ImportMethod>("opening_balance");
  const [mapping, setMapping] = useState<ColumnMapping>(emptyMapping);
  const [dateFormat, setDateFormat] = useState<DateFormat>("iso");
  const [openingBalanceDate, setOpeningBalanceDate] = useState(todayIsoDate);
  const [defaultPaymentMethod, setDefaultPaymentMethod] = useState("");
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [activeRequest, setActiveRequest] = useState<PreviewRequest | null>(null);
  const [result, setResult] = useState<ImportBatchDetail | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [previewing, setPreviewing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const buildRequest = (): PreviewRequest => ({
    path,
    sheet: inspection?.file.sheet ?? null,
    method,
    mapping,
    dateFormat,
    openingBalanceDate: method === "opening_balance" ? openingBalanceDate.trim() || null : null,
    defaultPaymentMethod: method === "known_history" ? defaultPaymentMethod || null : null,
  });

  const canPreview =
    Boolean(inspection) &&
    !inspection?.fileAlreadyImported &&
    mapping.name !== null &&
    (method === "opening_balance"
      ? mapping.openingAmount !== null &&
        (mapping.openingDate !== null || openingBalanceDate.trim() !== "")
      : mapping.originalAmount !== null && mapping.debtDate !== null);

  const runInspect = async (filePath: string, sheet: string | null) => {
    setInspecting(true);
    setError(null);
    try {
      const data = await importsApi.inspect(filePath, sheet);
      setInspection(data);
      setMapping(emptyMapping());
      setPreview(null);
      setActiveRequest(null);
      setResult(null);
      setStage("inspect");
    } catch (inspectError) {
      setInspection(null);
      setError(errorMessage(inspectError, "The file could not be read."));
    } finally {
      setInspecting(false);
    }
  };

  const chooseFile = async () => {
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Ledger files", extensions: ["csv", "xlsx", "xls"] }],
      });
      if (typeof selected !== "string") {
        return;
      }
      setPath(selected);
      await runInspect(selected, null);
    } catch (openError) {
      setError(errorMessage(openError, "The file picker could not be opened."));
    }
  };

  const changeSheet = (sheet: string) => {
    void runInspect(path, sheet);
  };

  const changeMethod = (next: ImportMethod) => {
    setMethod(next);
    setMapping((previous) => {
      const nextMapping = emptyMapping();
      nextMapping.name = previous.name;
      nextMapping.phone = previous.phone;
      nextMapping.guarantor = previous.guarantor;
      nextMapping.description = previous.description;
      nextMapping.notes = previous.notes;
      return nextMapping;
    });
    setPreview(null);
    setActiveRequest(null);
    setStage("inspect");
  };

  const changeMapping = (field: keyof ColumnMapping, index: number | null) => {
    setMapping((previous) => ({ ...previous, [field]: index }));
  };

  const previewImport = async () => {
    if (!inspection) {
      return;
    }
    const request = buildRequest();
    setPreviewing(true);
    setError(null);
    try {
      const data = await importsApi.preview(request);
      setPreview(data);
      setActiveRequest(request);
      setStage("preview");
    } catch (previewError) {
      setError(errorMessage(previewError, "The file could not be checked."));
    } finally {
      setPreviewing(false);
    }
  };

  const refreshPreview = async (message: string) => {
    setError(message);
    const request = activeRequest ?? buildRequest();
    setPreviewing(true);
    try {
      const data = await importsApi.preview(request);
      setPreview(data);
      setActiveRequest(request);
      setStage("preview");
    } catch (previewError) {
      setError(errorMessage(previewError, "Preview again before retrying the import."));
    } finally {
      setPreviewing(false);
    }
  };

  const handleImported = (detail: ImportBatchDetail) => {
    setResult(detail);
    setPreview(null);
    setActiveRequest(null);
    setStage("result");
    setError(null);
  };

  const reset = () => {
    setStage("inspect");
    setPath("");
    setInspection(null);
    setMethod("opening_balance");
    setMapping(emptyMapping());
    setDateFormat("iso");
    setOpeningBalanceDate(todayIsoDate());
    setDefaultPaymentMethod("");
    setPreview(null);
    setActiveRequest(null);
    setResult(null);
    setError(null);
  };

  return (
    <div className="space-y-5">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight">Import</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Bring an existing ledger into HALAAL Debt Manager. Every row is checked before anything is
          written, and the whole file imports in one transaction.
        </p>
      </header>

      <InspectStep
        inspection={inspection}
        inspecting={inspecting}
        error={stage === "inspect" ? error : null}
        onChooseFile={() => void chooseFile()}
        onSheetChange={changeSheet}
      />

      {inspection && !inspection.fileAlreadyImported && stage === "inspect" ? (
        <MappingStep
          headers={inspection.headers}
          method={method}
          onMethodChange={changeMethod}
          mapping={mapping}
          onMappingChange={changeMapping}
          dateFormat={dateFormat}
          onDateFormatChange={setDateFormat}
          openingBalanceDate={openingBalanceDate}
          onOpeningBalanceDateChange={setOpeningBalanceDate}
          defaultPaymentMethod={defaultPaymentMethod}
          onDefaultPaymentMethodChange={setDefaultPaymentMethod}
          canPreview={canPreview}
          previewing={previewing}
          onPreview={() => void previewImport()}
        />
      ) : null}

      {stage === "preview" && preview && activeRequest ? (
        <PreviewStep
          key={preview.previewFingerprint}
          preview={preview}
          request={activeRequest}
          error={error}
          onBack={() => {
            setError(null);
            setStage("inspect");
          }}
          onImported={handleImported}
          onConflict={(message) => void refreshPreview(message)}
        />
      ) : null}

      {stage === "result" && result ? <ImportResult detail={result} onReset={reset} /> : null}

      <ImportHistory />
    </div>
  );
}
