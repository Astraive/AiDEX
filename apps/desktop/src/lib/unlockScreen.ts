/** The launch screens own unlocking the drive: starting the app over returns to them, and drops what it had read. */
export const openUnlockScreen = (): void => window.location.reload();
