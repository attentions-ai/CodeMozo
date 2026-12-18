namespace Harbor.Quay;

public class Barge : Hull  // => inherits src/Hull.cs::Hull
{
    public Barge(string name) : base(name)  // => call src/Hull.cs::Hull.constructor
    {
    }

    public bool Ready { get; set; }

    public Tide Sail()  // => ref src/Tide.cs::Tide
    {
        return new Tide(this);  // => call src/Tide.cs::Tide; call src/Tide.cs::Tide.constructor
    }

    public override string Describe() => Name;  // => overrides src/Hull.cs::Hull.Describe; field src/Hull.cs::Hull.Name
}
