using System.Text.RegularExpressions;
namespace GIH.SDK;

// Offline review only. No API here can change device state.
public sealed record Snapshot(string Instance, string Collection, Guid Container,
    bool Complete, bool PhysicalUsb, int Interfaces, int Collections,
    int UsagePage, int Usage, bool HasKeyboardOrMouse, string Service, int InputBytes);

public static class Safety
{
    public static bool ReviewCandidate(Snapshot? selected, Snapshot? current) =>
        current is { Complete:true, PhysicalUsb:true, Interfaces:1, Collections:1,
            UsagePage:1, Usage:4 or 5, HasKeyboardOrMouse:false }
        && current == selected && current.Container != Guid.Empty
        && Regex.IsMatch(current.Instance ?? "", @"\AUSB\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&MI_[0-9A-F]{2})?\\[A-Za-z0-9&_-]+\z", RegexOptions.IgnoreCase)
        && Regex.IsMatch(current.Collection ?? "", @"\A(HID|USB)\\VID_[0-9A-F]{4}&PID_[0-9A-F]{4}(?:&MI_[0-9A-F]{2})?\\[A-Za-z0-9&_-]+\z", RegexOptions.IgnoreCase);
}
