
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
