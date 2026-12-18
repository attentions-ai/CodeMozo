namespace Harbor.Quay;

public abstract class Hull
{
    protected Hull(string name)
    {
        Name = name;  // => field ::Hull.Name
    }

    public string Name { get; }

    public abstract string Describe();
}
