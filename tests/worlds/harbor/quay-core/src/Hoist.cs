namespace Harbor.Quay;

public partial class Hoist
{
    public void Raise(Barge barge)  // => ref src/Barge.cs::Barge
    {
        Lock();  // => call src/Hoist.Lock.cs::Hoist.Lock
    }
}
