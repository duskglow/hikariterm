/** New random id for folders, sessions and profiles (same format as the backend's). */
export function new_id(): string {
  return crypto.randomUUID();
}
