import { useState } from "react";
import { Check, Copy, MessageCircle } from "lucide-react";

/** Enterprise WeChat contact saved on a qualification program. */
export interface SdkworkProgramContact {
  wecomQrUrl?: string;
  wecomId?: string;
  note?: string;
}

function readText(value: unknown): string | undefined {
  return typeof value === "string" && value.trim() ? value : undefined;
}

/** Map the wire `contact` object into the display model. */
export function mapProgramContact(value: unknown): SdkworkProgramContact {
  if (!value || typeof value !== "object") {
    return {};
  }
  const record = value as Record<string, unknown>;
  return {
    ...(readText(record.wecomQrUrl) ? { wecomQrUrl: readText(record.wecomQrUrl) } : {}),
    ...(readText(record.wecomId) ? { wecomId: readText(record.wecomId) } : {}),
    ...(readText(record.note) ? { note: readText(record.note) } : {}),
  };
}

export function hasProgramContact(contact: SdkworkProgramContact): boolean {
  return Boolean(contact.wecomQrUrl || contact.wecomId || contact.note);
}

export interface SdkworkProgramContactPanelProps {
  contact: SdkworkProgramContact;
  translate: (key: string, defaultValue: string) => string;
}

/**
 * Enterprise WeChat contact panel for qualification purchase surfaces.
 *
 * Renders the operator-configured QR code and WeCom id so a prospective
 * angel/board member can add the advisor directly. Hidden when the program has
 * no contact configured.
 */
export function SdkworkProgramContactPanel({
  contact,
  translate,
}: SdkworkProgramContactPanelProps) {
  const [copied, setCopied] = useState(false);
  if (!hasProgramContact(contact)) {
    return null;
  }
  const copyId = () => {
    if (!contact.wecomId) {
      return;
    }
    const clipboard = typeof navigator !== "undefined" ? navigator.clipboard : undefined;
    if (clipboard && typeof clipboard.writeText === "function") {
      void clipboard.writeText(contact.wecomId).then(
        () => setCopied(true),
        () => undefined,
      );
    }
  };
  return (
    <div
      className="mt-6 flex flex-col gap-4 rounded-3xl border border-emerald-200 bg-emerald-50/60 p-5 sm:flex-row sm:items-center sm:justify-between dark:border-emerald-500/20 dark:bg-emerald-500/5"
      data-program-contact-panel
    >
      <div className="flex items-start gap-3">
        <span className="mt-0.5 flex h-10 w-10 items-center justify-center rounded-2xl bg-emerald-100 text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300">
          <MessageCircle aria-hidden="true" className="h-5 w-5" />
        </span>
        <div>
          <h3 className="text-base font-bold text-zinc-900 dark:text-white">
            {translate("token_plan.program.contactTitle", "添加企业微信，直接联系")}
          </h3>
          <p className="mt-1 text-sm text-zinc-600 dark:text-zinc-400">
            {translate(
              "token_plan.program.contactHint",
              "扫码添加企业微信，专属顾问一对一沟通会员权益与加入流程。",
            )}
          </p>
          {contact.wecomId ? (
            <div className="mt-2 flex items-center gap-2 text-sm text-zinc-700 dark:text-zinc-300">
              <span>
                {translate("token_plan.program.contactWecomId", "企业微信号")}：
                <span className="font-semibold">{contact.wecomId}</span>
              </span>
              <button
                aria-label={translate("token_plan.program.contactCopy", "复制企业微信号")}
                className="inline-flex items-center gap-1 rounded-md border border-emerald-200 bg-white px-2 py-0.5 text-xs font-medium text-emerald-700 hover:bg-emerald-50 dark:border-emerald-500/30 dark:bg-transparent dark:text-emerald-300"
                onClick={copyId}
                type="button"
              >
                {copied ? <Check aria-hidden="true" className="h-3 w-3" /> : <Copy aria-hidden="true" className="h-3 w-3" />}
                {copied
                  ? translate("token_plan.program.contactCopied", "已复制")
                  : translate("token_plan.program.contactCopy", "复制")}
              </button>
            </div>
          ) : null}
          {contact.note ? (
            <p className="mt-2 text-xs text-zinc-500 dark:text-zinc-400">{contact.note}</p>
          ) : null}
        </div>
      </div>
      {contact.wecomQrUrl ? (
        <img
          alt={translate("token_plan.program.contactQrAlt", "企业微信二维码")}
          className="h-28 w-28 shrink-0 rounded-2xl border border-emerald-100 bg-white object-contain p-1 dark:border-emerald-500/20"
          src={contact.wecomQrUrl}
        />
      ) : null}
    </div>
  );
}
