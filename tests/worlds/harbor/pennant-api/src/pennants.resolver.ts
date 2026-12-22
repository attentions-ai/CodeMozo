import { Args, Mutation, Query, ResolveField, Resolver } from '@nestjs/graphql';
import { Query as HttpQuery } from '@nestjs/common';

@Resolver('Pennant')
export class PennantsResolver {
  @Query()
  pennants() {  // => contract src/pennants.graphql::Query.pennants
    return [];
  }

  // The decorator names the field.
  @Query('pennant')
  findOne(@Args('id') id: string) {  // => contract src/pennants.graphql::Query.pennant
    return { id };
  }

  @Mutation()
  hoist(@Args('id') id: string) {  // => contract src/pennants.graphql::Mutation.hoist
    return { id };
  }

  @ResolveField()
  owner() {  // => contract src/pennants.graphql::Pennant.owner
    return 'harbor';
  }

  // Not a function of GraphQL
  lockers() {
    return [];
  }
}

export class Plain {
  // Another package's decorator of the same name
  pennants(@HttpQuery() q: string) {
    return q;
  }
}
