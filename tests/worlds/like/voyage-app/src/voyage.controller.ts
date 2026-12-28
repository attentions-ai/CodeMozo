import { Body, Controller, Get, Param, Post } from '@nestjs/common';
import { CreateRemarkDto } from './dto/create-remark';
import { VoyageService } from './voyage.service';

@Controller('voyages')
export class VoyageController {
  constructor(private readonly service: VoyageService) {}

  @Get(':slug')
  async findOne(@Param('slug') slug: string) {
    return this.service.findOne(slug);
  }

  @Get(':slug/remarks')
  async listRemarks(@Param('slug') slug: string) {
    return this.service.findRemarks(slug);
  }

  @Post(':slug/remarks')
  async createRemark(@Param('slug') slug: string, @Body() body: CreateRemarkDto) {
    return this.service.addRemark(slug, body);
  }
}
