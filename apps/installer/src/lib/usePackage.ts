import { useCallback, useState } from "react";
import type { PackageReport } from "@aidex/client/dto/installer";
import { toAidexError, type AidexError } from "@aidex/client/errors";
import { choosePackage, findPackage } from "@aidex/client/installer";
import { useQuery } from "./useQuery";

export type PackageChoice = {
  /** The file the user chose, or else the package next to Setup. */
  report: PackageReport | null;
  error: AidexError | null;
  loading: boolean;
  /** The file dialog is open, or the chosen file is being checked. */
  choosing: boolean;
  choose: () => Promise<void>;
};

export function usePackage(): PackageChoice {
  const found = useQuery("package", findPackage);
  const [chosen, setChosen] = useState<PackageReport | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [error, setError] = useState<AidexError | null>(null);

  const choose = useCallback(async () => {
    setChoosing(true);
    setError(null);
    try {
      const report = await choosePackage();
      // Closing the dialog changes nothing.
      if (report) setChosen(report);
    } catch (caught) {
      setError(toAidexError(caught));
    } finally {
      setChoosing(false);
    }
  }, []);

  return {
    report: chosen ?? found.data,
    error: error ?? (chosen ? null : found.error),
    loading: found.loading && !chosen,
    choosing,
    choose,
  };
}
