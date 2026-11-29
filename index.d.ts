export interface CompiledProfile {
  preset: string;
  program: {rules: unknown[]};
  exclusions: string[];
}
export function profiles(): string[];
export function compileProfile(selector: string): CompiledProfile;
export function version(): string;

/** Run the native file-to-RDF command using OS stdio; returns its exit code. */
export function runCli(args: string[]): number;
