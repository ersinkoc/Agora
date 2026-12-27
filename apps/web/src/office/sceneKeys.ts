export const officeKey = (...parts: string[]) => JSON.stringify(parts);
export const boardKey = (machine: string, floor: string) => `board:${officeKey(machine, floor)}`;
