import { invokeCommand } from "@/lib/ipc";

export interface CompanySettings {
  name: string;
  address: string | null;
  phone: string | null;
  logoDataUrl: string | null;
}

export const companyKeys = {
  all: ["company"] as const,
};

export const companyApi = {
  get: () => invokeCommand<CompanySettings>("company_get"),
  update: (name: string, address: string | null, phone: string | null) =>
    invokeCommand<CompanySettings>("company_update", { name, address, phone }),
  setLogo: (dataBase64: string) =>
    invokeCommand<CompanySettings>("company_set_logo", { dataBase64 }),
  removeLogo: () => invokeCommand<CompanySettings>("company_remove_logo"),
};
