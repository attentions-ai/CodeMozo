using Harbor.Quay;

namespace Quay.Api.Components;

public partial class BargeCard
{
    public string Label() => Barge.Ready ? "ready" : "waiting";  // => field src/Quay.Api/Components/BargeCard.razor::BargeCard.Barge; field quay-core:src/Barge.cs::Barge.Ready
}
