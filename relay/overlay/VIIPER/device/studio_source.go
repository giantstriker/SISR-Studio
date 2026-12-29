package device

// StudioRelaySerial is reserved for the single private Steam input. It is
// short enough for USB/IP's fixed serial field. Existing DS4 sessions retain
// the 1111 prefix required by the DS4 serial feature report.
const StudioRelaySerial = "C1EA054CD4A1"

// XInput does not expose the USB serial. Only the private import carries this
// revision, so SDL can still separate it from Studio's game-facing Xbox 360.
const StudioRelayXboxVersion = 0x3531
