export interface CompiledProfile {
  preset: string;
  program: {rules: unknown[]};
  exclusions: string[];
}
export function profiles(): string[];
/** Every rule set that the command's --rules option accepts by name. */
export function ruleSets(): string[];
/** The rule sets that the command runs without --rules. */
export function defaultRuleSets(): string[];
export function compileProfile(selector: string): CompiledProfile;
export function version(): string;

/** Run the native command using OS stdio; args exclude the executable name. Returns its exit code. */
export function runCli(args: string[]): number;
