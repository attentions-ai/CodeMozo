namespace Harbor.Quay;

public class Logbook
{
    public static Logbook Empty() => new Logbook();  // => ref ::Logbook; call ::Logbook
}

public class Logbook<T>
{
    public void Add(T item)
    {
    }
}
