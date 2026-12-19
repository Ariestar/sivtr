import { Clipboard } from "nsh";
import { toast } from "../ui/toast";

/** Copies text through the native clipboard and reports the outcome as a toast. */
export async function copyText(text: string, successMessage: string): Promise<boolean> {
  try {
    const result = await Clipboard.writeText(text);
    if (result === "failed") {
      toast.error("Copy failed");
      return false;
    }
    toast.success(successMessage);
    return true;
  } catch {
    toast.error("Copy failed");
    return false;
  }
}
