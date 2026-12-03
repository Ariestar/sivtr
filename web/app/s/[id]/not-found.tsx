import { ShieldCheck } from "lucide-react";

export default function SharedSessionNotFound() {
  return (
    <div className="flex min-h-[60vh] items-center justify-center">
      <div className="w-full max-w-md border border-rule bg-card p-6 text-center">
        <span className="mx-auto grid h-10 w-10 place-items-center rounded-full border border-rule text-muted"><ShieldCheck className="h-5 w-5" /></span>
        <h1 className="mt-3 text-sm font-semibold text-ink">This link is not available</h1>
        <p className="mt-1 text-xs leading-5 text-muted">The capability is unknown, has expired, or has been revoked. Ask the owner for a new read-only link.</p>
        <p className="mt-4 font-mono text-[10px] text-muted">sivtr read-only share</p>
      </div>
    </div>
  );
}
