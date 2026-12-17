namespace Harbor.Quay;

public interface IMooring
{
    Barge Find(string name);  // => ref src/Barge.cs::Barge
}
