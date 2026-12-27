
// One mapped helper serves exactly one USB/IP device for its entire lifetime.
var studioImportMu sync.Mutex
var studioImported bool
func studioClaimImport() bool {
    studioImportMu.Lock()
    defer studioImportMu.Unlock()
    if studioImported { return false }
    studioImported = true
    return true
}

// A host poll may wait for fresh data even when the host can submit
// requests more often. Other controllers keep their descriptor timeout.
func studioInputWait(dev usb.Device, ep uint32, order *usbip.InputOrder) (time.Duration, *usbip.InputTurn) {
    if idle, ok := dev.(interface{ IdleReportInterval(uint32) time.Duration }); ok {
        if wait := idle.IdleReportInterval(ep); wait > 0 {
            return wait, order.Reserve()
        }
    }
    return endpointInterval(dev.GetDescriptor(), ep), nil
}
