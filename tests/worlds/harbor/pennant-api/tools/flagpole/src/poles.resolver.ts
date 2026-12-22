import { Query, Resolver } from '@nestjs/graphql';

// Another project of the repository, with no schema of its own. The schema of the pennants is not
// this project's, so its field of the same name is not linked.
@Resolver()
export class PolesResolver {
  @Query()
  pennants() {
    return [];
  }
}
