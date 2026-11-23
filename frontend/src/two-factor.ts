import { errorCode } from "./api.ts";

/** Error code the backend returns while required 2FA is not set up. */
export const SETUP_REQUIRED = "two_factor_setup_required";

export function isSetupRequired(error: unknown): boolean {
  return errorCode(error) === SETUP_REQUIRED;
}

/** Shows a server-rendered QR code as an image, never as inline markup. */
export function qrImageSource(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** Groups the base32 secret in fours for manual entry. */
export function formatSecret(secret: string): string {
  return secret.replace(/\s+/g, "").match(/.{1,4}/g)?.join(" ") ?? "";
}

/** Removes spaces a user may type or paste around a code. */
export function cleanCode(code: string): string {
  return code.replace(/\s+/g, "");
}

/** True for a six-digit authenticator code (as opposed to a recovery code). */
export function isAuthenticatorCode(code: string): boolean {
  return /^\d{6}$/.test(cleanCode(code));
}

/** Plain-text file content for saving recovery codes. */
export function recoveryCodesText(codes: string[], email: string, created: Date): string {
  return [
    "Tamara – Wiederherstellungscodes",
    `Konto: ${email}`,
    `Erstellt: ${created.toLocaleString("de-DE")}`,
    "",
    "Jeder Code funktioniert genau einmal, falls die Authenticator-App nicht verfügbar ist.",
    "",
    ...codes,
    "",
  ].join("\n");
}
