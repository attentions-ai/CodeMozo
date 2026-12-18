import { HttpClient } from '@angular/common/http';
import { Hold } from '../api/manifests';  // => import src/api/manifests.ts::Hold

export class HoldService {
  constructor(private http: HttpClient) {}

  hold(id: number) {
    return this.http.get<Hold>(`/api/holds/${id}`);  // ?? field ::HoldService.http; ref src/api/manifests.ts::Hold
  }
}
