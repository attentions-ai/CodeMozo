# The C# judge: Roslyn, the C# compiler, says what each name means. It reads .cs and .csproj files as
# data: it never runs MSBuild, never restores the packages of the code it reads, and builds nothing.
# `dotnet restore` below fetches only the judge's own package, Microsoft.CodeAnalysis.CSharp.
# Build: docker build -t codemozo-judge-cs judges/cs
FROM mcr.microsoft.com/dotnet/sdk:9.0
WORKDIR /src
COPY Judge.csproj ./
RUN dotnet restore
COPY Program.cs ./
RUN dotnet publish -c Release --no-restore -o /judge
ENTRYPOINT ["dotnet", "/judge/Judge.dll"]
