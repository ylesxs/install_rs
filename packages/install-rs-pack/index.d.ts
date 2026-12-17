export interface PackOptions {
  resources: string;
  config: string;
  output: string;
  arch?: 'x86' | 'x64';
}

/** Builds an installer and resolves to its absolute output path. */
export function pack(options: PackOptions): Promise<string>;
